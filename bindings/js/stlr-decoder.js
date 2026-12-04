// STLR decoder for browsers and Node: a thin wrapper over the stlr-wasm module (Rust).
// Plain script (no bundler, works from file://): defines the global `STLR`.
//
//   const d = await STLR.Decoder.open(arrayBuffer);               // whole file in memory
//   const d = await STLR.Decoder.openReader(STLR.blobReader(file)); // a local File/Blob, read in slices
//   const d = await STLR.Decoder.openReader(await STLR.urlReader(url)); // over HTTP with Range requests
//
//   d.timeline                // version 2 timeline (prototype files are converted)
//   d.captions                // captions kept inside prototype timelines, else []
//   d.entries                 // [{id, kind, offset, len}]
//   await d.read(id)          // Uint8Array: a stored picture or track, unchanged
//   await d.blob(id, type)    // the same as a Blob (zero-copy for local files)
//   d.frame(t)                // {scene, base: {bg: [r,g,b]} | {prev: t}, draws: [...]}
//   d.nextChange(t)           // next time the frame may change, or null
//   d.close()
//
// Opening a reader fetches only the header, index and timeline (a few KB); pictures and tracks are read when asked
// for. Errors are thrown as Error with the decoder's message.
// The module comes from STLR_WASM_BASE64 (dist/stlr.js embeds it) or from STLR.load(bytes | Response).
const STLR = (() => {
  let ready = null;

  function load(source) {
    if (!ready) {
      ready = (async () => {
        let bytes = source;
        if (!bytes && typeof STLR_WASM_BASE64 !== 'undefined') bytes = Uint8Array.from(atob(STLR_WASM_BASE64), (c) => c.charCodeAt(0));
        if (!bytes) throw new Error('stlr: no WebAssembly module (call STLR.load first)');
        if (typeof Response !== 'undefined' && bytes instanceof Response) bytes = await bytes.arrayBuffer();
        const { instance } = await WebAssembly.instantiate(bytes, {});
        return instance.exports;
      })();
      ready.catch(() => { ready = null; });   // a failed load can be retried with other bytes
    }
    return ready;
  }

  const td = new TextDecoder();

  // n >= 0: a length (or handle); n < 0: an error whose message has -n - 1 bytes
  function message(x, n) { return td.decode(new Uint8Array(x.memory.buffer, x.stlr_out_ptr(), -n - 1)); }
  function result(x, n) {
    if (n >= 0) return n;
    throw new Error('stlr: ' + message(x, n));
  }
  function copyIn(x, bytes) {   // into module memory; returns the pointer (ownership passes to the callee)
    const p = x.stlr_alloc(bytes.length);
    new Uint8Array(x.memory.buffer, p, bytes.length).set(bytes);
    return p;
  }

  // ---- readers: {size, read(offset, length) -> Promise<Uint8Array>, slice?(offset, length, type) -> Blob} ----
  function blobReader(blob) {
    return {
      size: blob.size,
      bytesRead: 0,
      async read(offset, length) { this.bytesRead += length; return new Uint8Array(await blob.slice(offset, offset + length).arrayBuffer()); },
      slice(offset, length, type) { return blob.slice(offset, offset + length, type); },
    };
  }

  async function urlReader(url, init = {}) {
    const get = (a, b) => fetch(url, { ...init, headers: { ...(init.headers || {}), Range: `bytes=${a}-${b}` } });
    const first = await get(0, 65535);
    if (first.status !== 206) throw new Error(`stlr: ${url}: the server does not support Range requests (status ${first.status})`);
    const size = Number((first.headers.get('Content-Range') || '').split('/')[1]);
    if (!(size >= 0)) throw new Error(`stlr: ${url}: no total size in Content-Range`);
    const head = new Uint8Array(await first.arrayBuffer());
    return {
      size,
      bytesRead: head.length,
      requests: 1,
      async read(offset, length) {
        if (offset + length <= head.length) return head.slice(offset, offset + length);   // already fetched
        const r = await get(offset, offset + length - 1);
        if (r.status !== 206) throw new Error(`stlr: ${url}: range request failed (status ${r.status})`);
        const b = new Uint8Array(await r.arrayBuffer());
        this.bytesRead += b.length; this.requests++;
        if (b.length !== length) throw new Error(`stlr: ${url}: short read at ${offset}`);
        return b;
      },
    };
  }

  class Decoder {
    constructor(x, h, reader) {
      this._x = x; this._h = h; this._reader = reader || null;
      const info = JSON.parse(this._text(x.stlr_info(h)));
      this.version = info.version; this.tier = info.tier; this.size = info.size;
      this.timeline = info.timeline; this.entries = info.entries; this.captions = info.captions;
      this._byId = new Map(info.entries.map((e) => [e.id, e]));
    }

    static async open(data) {
      const x = await load();
      const src = data instanceof Uint8Array ? data : new Uint8Array(data);
      return new Decoder(x, result(x, x.stlr_open(copyIn(x, src), src.length)));
    }

    static async openReader(reader) {
      const x = await load();
      const src = result(x, x.stlr_source_new(reader.size));
      try {
        let at = 0, len = Math.min(reader.size, 65536);
        for (let round = 0; round < 32; round++) {
          const bytes = await reader.read(at, len);
          result(x, x.stlr_source_add(src, at, copyIn(x, bytes), bytes.length));
          const h = x.stlr_source_open(src);
          if (h >= 0) return new Decoder(x, h, reader);
          const m = /^need (\d+) (\d+)$/.exec(message(x, h));
          if (!m) result(x, h);   // a real error: throws
          at = Number(m[1]);
          len = Math.min(Math.max(Number(m[2]), 65536), reader.size - at);
        }
        throw new Error('stlr: could not open (too many reads)');
      } finally {
        x.stlr_source_free(src);
      }
    }

    _bytes(n) { return new Uint8Array(this._x.memory.buffer, this._x.stlr_out_ptr(), result(this._x, n)).slice(); }

    _text(n) { return td.decode(this._bytes(n)); }

    _entry(id) {
      const e = this._byId.get(id);
      if (!e || id === 0) throw new Error(`stlr: no entry ${id}`);
      return e;
    }

    /** A stored picture or track (whole-file mode only; synchronous). */
    entry(id) { return this._bytes(this._x.stlr_entry(this._h, id)); }

    /** A stored picture or track, unchanged. */
    async read(id) {
      if (!this._reader) return this.entry(id);
      const e = this._entry(id);
      return this._reader.read(e.offset, e.len);
    }

    /** A stored picture or track as a Blob (no copy for local files). */
    async blob(id, type = '') {
      const e = this._entry(id);
      if (this._reader && this._reader.slice) return this._reader.slice(e.offset, e.len, type);
      return new Blob([await this.read(id)], { type });
    }

    frame(t) { return JSON.parse(this._text(this._x.stlr_frame(this._h, t))); }

    nextChange(t) { const v = this._x.stlr_next_change(this._h, t); return v < 0 ? null : v; }

    close() { if (this._h) { this._x.stlr_close(this._h); this._h = 0; } }
  }

  return { load, Decoder, blobReader, urlReader };
})();
if (typeof module !== 'undefined') module.exports = STLR;
