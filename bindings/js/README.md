# stlr (JavaScript)

The [STLR](https://github.com/jeet0474/stlr) decoder for browsers and Node: one script with the WebAssembly module
inside, no dependencies. It reads files and gives the draw list for any time; your page draws it (the
[web player](https://github.com/jeet0474/stlr/tree/main/player) shows how).

```js
const STLR = require('stlr');              // Node; in a page, <script src="stlr.js"> defines STLR
const d = await STLR.Decoder.open(arrayBuffer);                          // whole file in memory
// or read only what is needed: STLR.blobReader(file), await STLR.urlReader(url) (Range requests)
// const d = await STLR.Decoder.openReader(STLR.blobReader(file));

d.timeline;                 // scenes, tracks, chapters
d.frame(12.5);              // {scene, base: {bg} | {prev}, draws: [{type: "picture", id, src, dst, opacity} | ...]}
d.nextChange(12.5);         // when to draw again
await d.read(id);           // a stored picture (JPEG, PNG, WebP) or track, unchanged
d.close();
```

Encoding is not part of this package: use `stlr build`, or the C library or Python package.
