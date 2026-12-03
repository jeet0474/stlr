// Runs the web player's stlr.js in Node with stubs (no browser needed).
// usage: stlr build player/tests/fixtures/basic.json player/tests/fixtures/basic.stlr   (same for demo.json)
//        node player/tests/test_player.js [player dir] [basic.stlr] [demo.stlr]
const fs = require('fs'), vm = require('vm'), path = require('path');
const fx = (n) => path.join(__dirname, 'fixtures', n);
process.argv[2] = process.argv[2] || path.join(__dirname, '..');
process.argv[3] = process.argv[3] || fx('basic.stlr');
process.argv[4] = process.argv[4] || fx('demo.stlr');
const calls = []; const events = []; const keyHandlers = [];
const ccBtn = { style: {}, handlers: [], addEventListener(n, f) { this.handlers.push(f); } };
const ctx = new Proxy({}, { get: (_, k) => k === 'measureText' ? (t) => ({ width: t.length * 10 }) : k === 'fillText' ? (t) => calls.push(['text', t]) : k === 'drawImage' ? (...a) => calls.push(['img', a[0].id, ...a.slice(1)]) : k === 'fillRect' ? (...a) => calls.push(['fill', ...a]) : k === 'strokeRect' ? (...a) => calls.push(['stroke', ...a]) : undefined, set: () => true });
const mkCanvas = () => ({ getContext: () => ctx, style: {}, width: 0, height: 0 });
const videoEl = Object.assign(Object.create({ pause() {} }), { volume: 1, muted: false, style: {}, dispatchEvent: (e) => { events.push(e.type); return true; } });
// <audio> element stub: records where play() starts (the track is 6.857 s long)
const audioEl = { currentTime: 0, duration: 6.857, paused: true, volume: 1, muted: false, plays: [],
  play() { this.paused = false; this.plays.push(this.currentTime); return Promise.resolve(); }, pause() { this.paused = true; },
  addEventListener() {}, removeAttribute() {}, load() {} };
const timers = [];   // delays the player schedules (the audio start when the track begins later)
let released = 0;
const sandbox = {
  document: { getElementById: (id) => id === 'video' ? videoEl : id === 'ccBtn' ? ccBtn : mkCanvas(), createElement: (tag) => tag === 'audio' ? audioEl : mkCanvas(), addEventListener: (n, f) => { if (n === 'keydown') keyHandlers.push(f); } },
  Event: class { constructor(t) { this.type = t; } },
  DecompressionStream, WebAssembly, atob, Blob, Response, TextDecoder, DataView, Uint8Array, performance, console, Map, Set, Promise, Object, JSON,
  URL: { createObjectURL: () => 'blob:stub', revokeObjectURL() {} },
  createImageBitmap: async (b) => ({ id: b.size, size: b.size, width: 1000, height: 1000, close() { released++; } }),
  requestAnimationFrame: () => 1, cancelAnimationFrame() {},
  setTimeout: (f, ms) => { if (ms > 0) timers.push(ms); return setTimeout(f, ms); }, clearTimeout,
};
vm.createContext(sandbox);
const core = process.argv[2] + '/stlr-core.js';   // the WebAssembly decoder the player uses, when present
const pre = fs.existsSync(core) ? fs.readFileSync(core, 'utf8') + '\n;globalThis.STLR = STLR;\n' : '';
vm.runInContext(pre + fs.readFileSync(process.argv[2] + '/stlr.js', 'utf8') + '\n;globalThis.stlr = stlr;', sandbox);
const fileOf = (path) => ({ arrayBuffer: async () => { const b = fs.readFileSync(path); return b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength); } });
const file = { arrayBuffer: async () => { const b = fs.readFileSync(process.argv[3]); return b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength); } };
(async () => {
  const stlr = sandbox.stlr;
  await stlr.open(file);
  const ok = (c, m) => { console.log((c ? 'PASS ' : 'FAIL ') + m); if (!c) process.exitCode = 1; };
  ok(stlr.active, 'open() activates stlr mode');
  ok(Math.abs(videoEl.duration - 40) < 0.01, 'video.duration = ' + videoEl.duration + ' (expected 40)');
  ok(videoEl.paused === true, 'paused before play');
  ok(typeof videoEl.play === 'function', 'play() overridden');
  // a seek shows its frame once the pictures it needs are decoded (they are decoded on demand, not at open)
  const seek = async (t) => { calls.length = 0; videoEl.currentTime = t; await stlr.ready(); };
  // scene 2 (10..25 s): 2 image layers + background, flash rects only inside their windows
  events.length = 0; await seek(12);
  ok(events.includes('seeking') && events.includes('seeked'), '"seeking" then "seeked" around a seek');
  const imgs = calls.filter(c => c[0] === 'img'); const rects = calls.filter(c => c[0] !== 'img');
  ok(imgs.length === 2, 'scene 2 draws 2 image layers, got ' + imgs.length);
  ok(rects.filter(c => c[0] === 'fill').length >= 1, 'background fill present');
  ok(rects.filter(c => c[0] === 'stroke').length === 0, 'flash rects hidden 2 s into the scene');
  await seek(10.1);
  ok(calls.some(c => c[0] === 'stroke'), 'first flash (0-0.22 s) visible at 0.1 s');
  await seek(10.4);
  ok(calls.some(c => c[0] === 'stroke'), 'second flash (0.30-0.55 s) visible at 0.4 s');
  await seek(10.26);
  ok(!calls.some(c => c[0] === 'stroke'), 'gap between flashes hidden at 0.26 s');
  // fade into scene 3 at 25 s (fi 0.5): the previous frame is drawn underneath
  await seek(25.25);
  const fadeImgs = calls.filter(c => c[0] === 'img').length;
  ok(fadeImgs > 1, 'mid-fade draws previous scene underneath (' + fadeImgs + ' image draws > 1)');
  await seek(39);
  ok(released > 0 && stlr.stats.picturesReleased > 0, 'pictures far behind the position are released (' + stlr.stats.picturesReleased + ')');
  // soundtrack (starts at 1 s): from 0 s it is scheduled 1 s ahead at offset 0, from 3 s it plays at offset 2
  await seek(0); audioEl.plays.length = 0; timers.length = 0;
  events.length = 0; await videoEl.play();
  ok(videoEl.paused === false && events.includes('play'), 'play() -> paused=false and "play" event');
  ok(audioEl.plays.length === 0 && timers.some((ms) => Math.abs(ms - 1000) < 10), 'audio scheduled 1 s ahead, not started yet (' + JSON.stringify(timers) + ')');
  audioEl.plays.length = 0; await seek(3);
  ok(audioEl.plays.length === 1 && Math.abs(audioEl.plays[0] - 2) < 0.01, 'seek to 3 s restarts the track at offset 2 s (' + JSON.stringify(audioEl.plays) + ')');
  audioEl.plays.length = 0; await seek(20);
  ok(audioEl.plays.length === 0 && audioEl.paused, 'after the 6.9 s track has ended nothing plays');
  videoEl.pause();
  ok(videoEl.paused === true && events.includes('pause'), 'pause() -> "pause" event');
  videoEl.volume = 0.5; videoEl.muted = true;
  ok(videoEl.volume === 0.5 && videoEl.muted === true, 'volume/muted pass through');
  await new Promise(r => setTimeout(r, 10));
  ok(events.includes('loadedmetadata'), '"loadedmetadata" fired after open()');
  stlr.close();
  ok(!stlr.active && videoEl.play === undefined && videoEl.currentTime === undefined, 'close() restores the plain video element (no overrides left)');
  console.log('stats', JSON.stringify(stlr.stats));
  if (process.argv[4]) {                                   // pan & zoom demo: 3 scenes of 4 s
    await stlr.open(fileOf(process.argv[4]));
    const src = async (t) => { await seek(t); return calls.filter(c => c[0] === 'img' && c.length === 10).pop(); };
    const a = await src(0.01), b = await src(3.99);                      // zoom in: crop 1.0 -> 0.5 of the image
    ok(a && Math.abs(a[4] - 1000) < 5 && Math.abs(b[4] - 500) < 5 && Math.abs(b[2] - 250) < 5, 'zoom-in: source width 1000 -> 500, x 0 -> 250 (' + (a && a[4]) + ' -> ' + (b && b[4]) + ')');
    const c = await src(4.6), d = await src(7.99);                       // pan (scene 2, 4..8 s): crop x 0 -> 0.4 at constant width 0.6
    ok(c && d && d[2] > c[2] + 250 && Math.abs(d[4] - 600) < 5, 'pan: source x moves right at constant width 600 (' + (c && c[2].toFixed(0)) + ' -> ' + (d && d[2].toFixed(0)) + ')');
    await seek(2); const n1 = stlr.stats.draws; await seek(2.1);
    ok(stlr.stats.draws > n1, 'moving frames are redrawn (not treated as static)');
    // captions: CC button shown for files with subs, text drawn only when switched on, "c" key toggles
    ok(ccBtn.style.display === '', 'CC button visible for a file with captions');
    await seek(1);
    ok(!calls.some(c => c[0] === 'text'), 'captions off by default');
    ccBtn.handlers[0]();
    ok(calls.some(c => c[0] === 'text' && c[1].startsWith('Zoom in')), 'CC on: caption text drawn (' + (calls.find(c => c[0] === 'text') || [])[1] + ')');
    keyHandlers[0]({ key: 'c', preventDefault() {} });
    ok(!stlr.captions, '"c" key toggles captions off');
    stlr.close();
    ok(ccBtn.style.display === 'none', 'CC button hidden after close');
  }
})().catch(e => { console.error('ERROR', e); process.exit(1); });
