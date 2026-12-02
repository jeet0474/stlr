// STLR decoder for browsers and Node: a thin wrapper over the stlr-wasm module (Rust).
// Plain script (no bundler, works from file://): defines the global `STLR`.
//
//   const d = await STLR.Decoder.open(arrayBuffer);   // throws Error with the decoder's message
//   d.timeline                                         // version 2 timeline (prototype files are converted)
//   d.captions                                         // captions kept inside prototype timelines, else []
//   d.entry(id)                                        // Uint8Array: a stored picture or track, unchanged
//   d.frame(t)                                         // {scene, base: {bg: [r,g,b]} | {prev: t}, draws: [...]}
//   d.nextChange(t)                                    // next time the frame may change, or null
//   d.close()
//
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
    }
    return ready;
  }

  const td = new TextDecoder();

  // n >= 0: a length (or handle); n < 0: an error whose message has -n - 1 bytes
  function result(x, n) {
    if (n >= 0) return n;
    throw new Error('stlr: ' + td.decode(new Uint8Array(x.memory.buffer, x.stlr_out_ptr(), -n - 1)));
  }

  class Decoder {
    constructor(x, h) {
      this._x = x; this._h = h;
      const info = JSON.parse(this._text(x.stlr_info(h)));
      this.version = info.version; this.tier = info.tier;
      this.timeline = info.timeline; this.entries = info.entries; this.captions = info.captions;
    }

    static async open(data) {
      const x = await load();
      const src = data instanceof Uint8Array ? data : new Uint8Array(data);
      const p = x.stlr_alloc(src.length);
      new Uint8Array(x.memory.buffer, p, src.length).set(src);
      return new Decoder(x, result(x, x.stlr_open(p, src.length)));   // the module owns the buffer from here on
    }

    _bytes(n) { return new Uint8Array(this._x.memory.buffer, this._x.stlr_out_ptr(), result(this._x, n)).slice(); }

    _text(n) { return td.decode(this._bytes(n)); }

    entry(id) { return this._bytes(this._x.stlr_entry(this._h, id)); }

    frame(t) { return JSON.parse(this._text(this._x.stlr_frame(this._h, t))); }

    nextChange(t) { const v = this._x.stlr_next_change(this._h, t); return v < 0 ? null : v; }

    close() { if (this._h) { this._x.stlr_close(this._h); this._h = 0; } }
  }

  return { load, Decoder };
})();
if (typeof module !== 'undefined') module.exports = STLR;
