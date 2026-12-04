// stlr.js - .stlr support for the web player, on top of the STLR decoder (stlr-core.js: Rust compiled to WebAssembly).
// The decoder says what to draw at each moment; this file draws it on a canvas, plays the audio track and shows
// captions. It does NOT change the player's logic: while a .stlr is open it replaces the <video> element's
// currentTime/duration/paused/play/pause/volume/muted with its own and fires the usual events
// (play, pause, seeking, seeked, waiting, playing, timeupdate, loadedmetadata, ended).
//
// Memory and streaming: files are read in slices (local files) or by HTTP Range requests (URLs), never loaded whole.
// Pictures are decoded only around the playing position and released behind it; the audio track plays from a
// slice of the file through an <audio> element, decoded as it plays.
const stlr = (() => {
  const video = document.getElementById('video');
  const canvas = document.getElementById('stlrCanvas');
  const g0 = canvas.getContext('2d');
  const PICTURE = { 'jpg': 'image/jpeg', 'png': 'image/png', 'webp': 'image/webp' };
  const AHEAD = 10, BEHIND = 2;          // seconds of pictures kept decoded around the playing position
  const KEEP_AHEAD = 20, KEEP_BEHIND = 6; // wider window before a picture is released (no reload churn at the edges)
  const MAX_LOADS = 4;                   // pictures decoded at the same time
  // The compressed bytes of pictures already read are kept, so a picture that comes back later is decoded again but
  // never fetched again. When the budget is full, the one whose next use is furthest away goes first. (Keeping decoded
  // pictures too saved only decode time, at several times the memory: measured with tests/reuse_cost.py.)
  const STORED_BUDGET = 64e6;

  let D = null, reader = null, dur = 0, active = false, playing = false, stalled = false, wall = 0, pos = 0;
  let raf = 0, lastTU = 0, lastSig = '', lastManage = 0, lastSync = 0, fps = 30, shownT = -1, validUntil = -1, shownCue = null;
  let scenes = [], kinds = new Map(), pics = new Map(), queue = [], loading = 0, waiters = [], pending = false;
  let uses = new Map(), stored = new Map(), storedBytes = 0;   // picture id -> [[t0, t1], ...]; id -> Blob
  let track = null, cues = [], vol = 1, muted = false;
  let tracksLoading = null;   // the audio and captions, loading after the first frame is shown; playback waits for them
  const stats = {
    draws: 0, lastDrawMs: 0, audioSeconds: 0, stalls: 0,
    picturesLoaded: 0, picturesReleased: 0, picturesResident: 0, pictureBytesResident: 0,
    maxPicturesResident: 0, maxPictureBytesResident: 0,
    get bytesRead() { return reader ? reader.bytesRead || 0 : 0; },
  };
  const pool = [];
  let opening = 0;   // bumped by every open()/close(): an open() that is overtaken stops and frees what it loaded
  const aborted = () => Object.assign(new Error('superseded by a newer open() or close()'), { name: 'AbortError' });
  const emit = (n) => video.dispatchEvent(new Event(n));
  const rgb = (c) => 'rgb(' + c.join(',') + ')';

  // ---- which pictures are needed when ----
  function index(d) {   // per scene: [t0, t1, picture ids]; scenes are sorted by t0 (SPEC 3.1)
    kinds = new Map(d.entries.map((e) => [e.id, e.kind]));
    scenes = d.timeline.visual.scenes.map((s) => [s.t0, s.t1, [...new Set(s.layers.filter((l) => l.a !== undefined).map((l) => l.a))]]);
    uses = new Map();
    for (const [t0, t1, ids] of scenes) ids.forEach((id) => (uses.get(id) || uses.set(id, []).get(id)).push([t0, t1]));
  }
  function nextUse(id, t) {   // seconds until the picture is on screen again (0 if it is now), Infinity if never
    for (const [t0, t1] of uses.get(id) || []) if (t1 > t) return Math.max(0, t0 - t);
    return Infinity;
  }
  const furthestFirst = (ids, t) => ids.sort((a, b) => nextUse(b, t) - nextUse(a, t));
  function storedBlob(d, id) {   // the compressed bytes, read once
    const kept = stored.get(id);
    if (kept) return Promise.resolve(kept);
    return d.blob(id, PICTURE[kinds.get(id)]).then((b) => {
      if (D === d && !stored.has(id)) {
        stored.set(id, b); storedBytes += b.size;
        for (const old of furthestFirst([...stored.keys()], pos)) {
          if (storedBytes <= STORED_BUDGET) break;
          if (old !== id) { storedBytes -= stored.get(old).size; stored.delete(old); }
        }
      }
      return b;
    });
  }
  function idsBetween(a, b) {   // pictures of scenes overlapping [a, b]
    let lo = 0, hi = scenes.length;
    while (lo < hi) { const m = (lo + hi) >> 1; if (scenes[m][1] <= a) lo = m + 1; else hi = m; }
    // a scene starting inside the window may cross-fade from the one before it, so keep that one's pictures too
    const from = lo > 0 && lo < scenes.length && scenes[lo][0] >= a ? lo - 1 : lo;
    const out = new Set();
    for (let i = from; i < scenes.length && scenes[i][0] <= b; i++) scenes[i][2].forEach((id) => out.add(id));
    return out;
  }
  // A cross-fade starts from the previous scene's last frame, which may itself be mid-fade. Like the Rust renderer,
  // follow that chain back (with no depth limit: a file can chain thousands of fades) to a frame drawn on the
  // background, or to the start frame kept from the last draw (`held`).
  let held = { at: undefined, c: null };
  function chainOf(f) {
    const chain = [f];
    for (let at = f.base.prev; at !== undefined && at !== held.at; at = chain[chain.length - 1].base.prev) chain.push(D.frame(at));
    return chain;
  }
  function idsForFrame(t, first) {   // pictures the frame at t draws, including its cross-fade chain (as draw() does)
    const out = new Set();
    for (const f of chainOf(first || D.frame(t))) f.draws.forEach((c) => c.type === 'picture' && out.add(c.id));
    return out;
  }
  const isReady = (ids) => [...ids].every((id) => pics.get(id) && (pics.get(id).bmp || pics.get(id).failed));   // a broken picture is skipped

  // ---- decoding and releasing pictures ----
  function request(id, urgent) {
    if (pics.has(id)) return pics.get(id).done;
    const p = { bmp: null, bytes: 0 };
    p.done = new Promise((resolve) => { p.resolve = resolve; });
    pics.set(id, p);
    urgent ? queue.unshift(id) : queue.push(id);
    pump();
    return p.done;
  }
  function pump() {
    while (loading < MAX_LOADS && queue.length) {
      const id = queue.shift(), p = pics.get(id), d = D;
      if (!p) continue;
      loading++;
      storedBlob(d, id)
        .then((b) => createImageBitmap(b))
        .then((bmp) => {
          if (D !== d || pics.get(id) !== p) { bmp.close(); return; }   // closed or released meanwhile
          p.bmp = bmp; p.bytes = bmp.width * bmp.height * 4;
          stats.picturesLoaded++; stats.picturesResident++; stats.pictureBytesResident += p.bytes;
          stats.maxPicturesResident = Math.max(stats.maxPicturesResident, stats.picturesResident);
          stats.maxPictureBytesResident = Math.max(stats.maxPictureBytesResident, stats.pictureBytesResident);
        })
        .catch((err) => { console.warn('stlr: picture', id, err); p.failed = true; })   // not retried
        .finally(() => { loading--; p.resolve(); pump(); });
    }
  }
  function release(id) {
    const p = pics.get(id);
    pics.delete(id);
    if (p && p.bmp) {
      p.bmp.close();
      stats.picturesReleased++; stats.picturesResident--; stats.pictureBytesResident -= p.bytes;
    }
  }
  function manage(t, f) {   // decode what is coming up, release what is far away
    const now = idsForFrame(t, f);
    now.forEach((id) => request(id, true));
    idsBetween(t - BEHIND, t + AHEAD).forEach((id) => request(id, false));
    const keep = idsBetween(t - KEEP_BEHIND, t + KEEP_AHEAD);
    now.forEach((id) => keep.add(id));
    queue = queue.filter((id) => {
      if (keep.has(id)) return true;
      const p = pics.get(id);
      pics.delete(id);
      if (p) p.resolve();   // nobody waits for it any more, but never leave a promise hanging
      return false;
    });
    for (const id of [...pics.keys()]) if (!keep.has(id)) release(id);
    return now;
  }

  // ---- loading the other tracks ----
  const pick = (list) => list.find((t) => t.default) || list[0];
  async function loadAudio(d) {   // an <audio> element on the stored file: the browser decodes it as it plays
    const t = pick((d.timeline.tracks || []).filter((t) => t.type === 'audio'));
    if (!t) return null;
    const el = document.createElement('audio');
    const url = URL.createObjectURL(await d.blob(t.id, t.mime.split(';')[0].trim()));
    el.preload = 'auto';
    el.addEventListener('loadedmetadata', () => { stats.audioSeconds = el.duration; });
    el.src = url;
    return { start: t.start || 0, el, url, timer: 0 };
  }
  function parseCues(text) {   // WebVTT or SubRip: [[t0, t1, text], ...]
    const sec = (s) => s.trim().replace(',', '.').split(':').reduce((a, v) => a * 60 + parseFloat(v), 0);
    const out = [];
    for (const block of text.replace(/\r/g, '').split(/\n\n+/)) {
      const lines = block.split('\n'), i = lines.findIndex((l) => l.includes('-->'));
      if (i < 0) continue;
      const [a, b] = lines[i].split('-->');
      out.push([sec(a), sec(b.trim().split(/\s+/)[0]), lines.slice(i + 1).join(' ').replace(/<[^>]+>/g, '')]);
    }
    return out;
  }
  async function loadCaptions(d) {
    if (d.captions.length) return d.captions[0].cues;   // prototype files keep captions inside the timeline
    const t = pick((d.timeline.tracks || []).filter((t) => t.type === 'subtitles' && /vtt|subrip|srt/.test(t.mime)));
    if (!t) return [];
    return parseCues(new TextDecoder().decode(await d.read(t.id))).map(([a, b, s]) => [a + (t.start || 0), b + (t.start || 0), s]);
  }

  // ---- drawing: the decoder's draw list, as is ----
  function sized(i) {   // a spare canvas of the video's size (files differ in size)
    const [W, H] = D.timeline.visual.canvas;
    if (!pool[i]) pool[i] = document.createElement('canvas');
    if (pool[i].width !== W || pool[i].height !== H) { pool[i].width = W; pool[i].height = H; }
    return pool[i];
  }
  function draw(g, f) {
    const [W, H] = D.timeline.visual.canvas, chain = chainOf(f), first = chain[chain.length - 1];
    // draw the chain oldest first on a spare canvas: each frame's base is the one before it, already there
    const spare = chain.length > 1 ? sized(0) : null, work = spare ? spare.getContext('2d') : g;
    work.globalAlpha = 1;
    if (first.base.prev !== undefined) work.drawImage(held.c, 0, 0);
    else { work.fillStyle = first.base.bg ? rgb(first.base.bg) : D.timeline.visual.bg || '#000'; work.fillRect(0, 0, W, H); }
    if (chain.length > 1) {
      let complete = true;
      for (let i = chain.length - 1; i >= 1; i--) complete = paint(work, chain[i]) && complete;
      if (complete) {   // keep the start frame only when every picture in it was drawn
        const c = sized(held.c === pool[1] ? 2 : 1);
        c.getContext('2d').drawImage(spare, 0, 0);
        held = { at: f.base.prev, c };
      }
      g.globalAlpha = 1; g.drawImage(spare, 0, 0);
    }
    paint(g, f);
  }
  function paint(g, f) {   // f's draws over what is on g; false if a picture was not loaded yet
    let complete = true;
    for (const c of f.draws) {
      const [x, y, w, h] = c.dst;
      if (c.type === 'rect') {
        g.fillStyle = g.strokeStyle = rgb(c.color);
        const s = c.stroke;
        if (s) { g.lineWidth = s; g.strokeRect(x + s / 2, y + s / 2, w - s, h - s); } else g.fillRect(x, y, w, h);
      } else if (c.type === 'picture') {
        const p = pics.get(c.id), bmp = p && p.bmp, [sx, sy, sw, sh] = c.src;
        if (!bmp) { complete = complete && !!(p && p.failed); continue; }   // a broken picture stays skipped
        g.globalAlpha = c.opacity;
        g.drawImage(bmp, sx * bmp.width, sy * bmp.height, sw * bmp.width, sh * bmp.height, x, y, w, h);
        g.globalAlpha = 1;
      }
    }
    return complete;
  }
  // ---- captions: drawn on top, toggled with CC / "c" ----
  let capsOn = false;
  const ccBtn = document.getElementById('ccBtn');
  function cueAt(t) {
    const c = cues.find((c) => c[0] <= t && t < c[1]);
    return c ? c[2] : null;
  }
  function drawCaption(g, text) {
    const [W, H] = D.timeline.visual.canvas, size = Math.max(12, Math.round(H * 0.028));
    g.font = size + 'px sans-serif';
    const lines = [];
    let cur = '';
    for (const w of text.split(/\s+/)) {
      const cand = cur ? cur + ' ' + w : w;
      if (cur && g.measureText(cand).width > W * 0.86) { lines.push(cur); cur = w; } else cur = cand;
    }
    lines.push(cur);
    const lh = Math.round(size * 1.3), y0 = Math.round(H * 0.94) - lh * lines.length;
    const bw = Math.max(...lines.map((l) => g.measureText(l).width));
    g.fillStyle = 'rgba(0,0,0,0.67)';
    g.fillRect((W - bw) / 2 - 16, y0 - 10, bw + 32, lh * lines.length + 16);
    g.fillStyle = '#fff'; g.textBaseline = 'top'; g.textAlign = 'center';
    lines.forEach((l, k) => g.fillText(l, W / 2, y0 + k * lh));
  }
  function setCaptions(on) {
    capsOn = !!on;
    if (ccBtn) ccBtn.style.opacity = capsOn ? '1' : '0.5';
    if (D) render(true);
  }
  if (ccBtn) ccBtn.addEventListener('click', () => setCaptions(!capsOn));
  document.addEventListener('keydown', (e) => { if (active && (e.key === 'c' || e.key === 'C')) { setCaptions(!capsOn); e.preventDefault(); } });

  // Draw the frame at the current position if its pictures are decoded; otherwise ask for them and draw when they
  // arrive. Returns whether the frame is on screen.
  // Time is snapped to the video's frame grid (as a decoded MP4 shows frames), and nothing is asked of the decoder
  // until the next video frame, or at all while the frame cannot change (decoder.nextChange).
  function render(force) {
    const raw = Math.min(cur(), dur - 1e-3);
    const t = Math.min((Math.floor(raw * fps) + 0.5) / fps, dur - 1e-3), cue = capsOn ? cueAt(t) : null;
    if (!force && cue === shownCue && t >= shownT && (t === shownT || t < validUntil)) {
      if (waiters.length) { emit('seeked'); waiters.splice(0).forEach((w) => w()); }
      return true;   // this frame is already on screen
    }
    const f = D.frame(t);
    const need = force ? manage(t, f) : idsForFrame(t, f);
    if (!force) need.forEach((id) => request(id, true));
    if (!isReady(need)) {
      shownT = validUntil = -1;   // nothing valid on screen until this frame is drawn
      if (!pending) {
        pending = true;
        const d = D;
        Promise.all([...need].map((id) => request(id, true))).then(() => {
          if (D !== d) return;
          pending = false;
          if (!stalled) render(true);   // while playing, tick() resumes and draws
        });
      }
      return false;
    }
    const sig = JSON.stringify(f) + '|' + cue;   // same draw list and caption = same picture on screen
    if (force || sig !== lastSig) {
      lastSig = sig;
      const t0 = performance.now();
      draw(g0, f);
      if (cue) drawCaption(g0, cue);
      stats.draws++; stats.lastDrawMs = +(performance.now() - t0).toFixed(1);
    }
    const next = D.nextChange(t);
    shownT = t; validUntil = next == null ? Infinity : next; shownCue = cue;
    if (waiters.length) { emit('seeked'); waiters.splice(0).forEach((w) => w()); }
    return true;
  }

  // ---- audio: one track, kept in step with the clock ----
  function applyVol() { if (track) { track.el.volume = vol; track.el.muted = muted; } }
  function stopAudio() { if (track) { clearTimeout(track.timer); track.el.pause(); } }
  function startAudio(T) {
    stopAudio();
    if (!track) return;
    applyVol();
    const el = track.el, into = T - track.start;
    if (into < 0) {
      track.timer = setTimeout(() => { if (playing && !stalled) { el.currentTime = 0; el.play().catch(() => {}); } }, -into * 1000);
    } else if (!(into >= el.duration) && T < dur) {
      el.currentTime = into;
      el.play().catch(() => {});
    }
  }
  function syncAudio(t) {   // correct drift between the clock and the audio element
    if (!track || track.el.paused) return;
    const want = t - track.start;
    if (want >= 0 && Math.abs(track.el.currentTime - want) > 0.25) track.el.currentTime = want;
  }

  // ---- clock / HTMLMediaElement-style API ----
  const cur = () => playing && !stalled ? Math.min(dur, pos + (performance.now() - wall) / 1000) : pos;
  function tick() {
    if (!active || !playing) return;
    const t = cur(), now = performance.now();
    if (!stalled && (tracksLoading || !render(false))) {   // audio or this frame's pictures not there yet: hold the clock
      pos = t; stalled = true; stats.stalls++; stopAudio(); emit('waiting');
    } else if (stalled && !tracksLoading && isReady(idsForFrame(pos))) {
      stalled = false; wall = performance.now(); startAudio(pos); render(true); emit('playing');
    }
    if (now - lastManage > 500) { lastManage = now; manage(cur()); }
    if (now - lastSync > 1000) { lastSync = now; syncAudio(cur()); }
    if (now - lastTU > 250) { lastTU = now; emit('timeupdate'); }
    if (!stalled && t >= dur) { pos = dur; playing = false; stopAudio(); emit('timeupdate'); emit('pause'); emit('ended'); return; }
    raf = requestAnimationFrame(tick);
  }
  function seek(v) {
    pos = Math.max(0, Math.min(dur, +v || 0)); wall = performance.now();
    emit('seeking');
    waiters.push(() => {});   // render() fires 'seeked' once the frame is on screen
    const shown = render(true);
    if (playing) {
      if (shown && !tracksLoading) { stalled = false; startAudio(pos); }
      else if (!stalled) { stalled = true; stats.stalls++; stopAudio(); emit('waiting'); }
    }
    emit('timeupdate');
  }
  const api = {
    currentTime: { get: () => (D ? cur() : 0), set: seek },
    duration: { get: () => (D ? dur : NaN) },
    paused: { get: () => !playing },
    ended: { get: () => !!D && !playing && pos >= dur },
    volume: { get: () => vol, set: (v) => { vol = Math.max(0, Math.min(1, +v)); applyVol(); } },
    muted: { get: () => muted, set: (v) => { muted = !!v; applyVol(); } },
  };
  const methods = {
    play() {
      if (!D) return Promise.reject(new Error('no stlr loaded'));
      if (playing) return Promise.resolve();
      if (pos >= dur) pos = 0;
      wall = performance.now(); playing = true; stalled = false; lastSig = '';
      if (render(true) && !tracksLoading) startAudio(pos); else { stalled = true; stats.stalls++; emit('waiting'); }
      emit('play'); cancelAnimationFrame(raf); raf = requestAnimationFrame(tick);
      return Promise.resolve();
    },
    pause() { if (!playing) return; pos = cur(); playing = false; stalled = false; stopAudio(); emit('pause'); },
  };

  function attach() {
    vol = video.volume; muted = video.muted;
    video.pause();
    for (const k in api) Object.defineProperty(video, k, { ...api[k], configurable: true });
    for (const k in methods) Object.defineProperty(video, k, { value: methods[k], configurable: true, writable: true });
    video.style.display = 'none'; canvas.style.display = 'block';
    if (ccBtn) { ccBtn.style.display = cues.length ? '' : 'none'; ccBtn.style.opacity = capsOn ? '1' : '0.5'; }
    active = true;
  }
  function freeAll() {
    queue.forEach((id) => pics.get(id) && pics.get(id).resolve());
    for (const id of [...pics.keys()]) release(id);
    queue = []; waiters.splice(0).forEach((w) => w()); pending = false;
    if (track) {
      // Revoke the blob URL only after the element has let go of it: revoking while a media element still holds it
      // hangs the page in Edge (found by tests/test_player_browser.py).
      const { el, url } = track;
      let revoked = false;
      const revoke = () => { if (!revoked) { revoked = true; URL.revokeObjectURL(url); } };
      stopAudio();
      el.addEventListener('emptied', revoke, { once: true });
      setTimeout(revoke, 10000);
      el.removeAttribute('src');
      if (el.load) el.load();
    }
    track = null; cues = []; scenes = []; tracksLoading = null; held = { at: undefined, c: null }; uses = new Map(); stored = new Map(); storedBytes = 0;
  }
  function detach() {   // also during an open() that has not attached yet: its pictures and decoder go too
    playing = false; stalled = false; cancelAnimationFrame(raf);
    if (active) {
      for (const k of [...Object.keys(api), ...Object.keys(methods)]) delete video[k];
      canvas.style.display = 'none'; video.style.display = '';
      if (ccBtn) ccBtn.style.display = 'none';
      active = false;
    }
    freeAll();
    if (D) D.close();
    D = null; reader = null;
  }

  async function decoderFor(source) {
    if (typeof source === 'string') { const r = await STLR.urlReader(source); return [await STLR.Decoder.openReader(r), r]; }
    if (source && typeof source.slice === 'function' && typeof source.size === 'number') {
      const r = STLR.blobReader(source);
      return [await STLR.Decoder.openReader(r), r];
    }
    return [await STLR.Decoder.open(await source.arrayBuffer()), null];   // anything else: read whole
  }

  return {
    get active() { return active; },
    stats,
    /** Open a File/Blob (read in slices), a URL (HTTP Range requests) or anything with arrayBuffer(). */
    async open(source) {
      const me = ++opening;
      detach();
      const [d, r] = await decoderFor(source);   // checks the file; refuses features it can't draw
      if (me !== opening) { d.close(); throw aborted(); }
      D = d; reader = r; dur = d.timeline.visual.dur; fps = d.timeline.visual.fps || 30; pos = 0; playing = false; stalled = false; lastSig = ''; shownT = validUntil = -1;
      Object.assign(stats, { picturesLoaded: 0, picturesReleased: 0, picturesResident: 0, pictureBytesResident: 0,
        maxPicturesResident: 0, maxPictureBytesResident: 0, stalls: 0, audioSeconds: 0 });
      index(d);
      try {
        // only the first frame's pictures before showing anything; what comes next, the audio and the captions
        // load after it, so the first frame does not wait for the whole audio track
        await Promise.all([...idsForFrame(0)].map((id) => request(id, true)));
        if (me !== opening) throw aborted();
      } catch (err) {
        if (D === d) { freeAll(); d.close(); D = null; reader = null; }
        throw err;
      }
      canvas.width = d.timeline.visual.canvas[0]; canvas.height = d.timeline.visual.canvas[1];
      attach(); render(true); manage(0);
      setTimeout(() => { emit('loadedmetadata'); emit('timeupdate'); }, 0);   // after the caller has attached its listeners
      const loading = tracksLoading = Promise.all([loadCaptions(d), loadAudio(d)]).then(([c, t]) => {
        if (me !== opening) { if (t) URL.revokeObjectURL(t.url); return; }   // a newer open() or close() came first
        cues = c; track = t; applyVol();
        if (ccBtn && active) ccBtn.style.display = cues.length ? '' : 'none';
        if (capsOn) render(true);   // a caption may be due on the frame already shown
      }).catch((err) => { console.warn('stlr: audio or captions not loaded:', err); })
        .finally(() => { if (tracksLoading === loading) tracksLoading = null; });
    },
    /** Resolves when the frame at the current position is on screen (after a seek, its pictures are decoded). */
    ready() { return D && render(false) ? Promise.resolve() : new Promise((res) => waiters.push(res)); },
    close() { opening++; detach(); },
    get captions() { return capsOn; },
    set captions(on) { setCaptions(on); },
  };
})();
