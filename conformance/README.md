# Conformance

Files that any STLR implementation can test itself against ([SPEC 6](../SPEC.md#6-conformance)).

```
files/valid/NAME.stlr      a valid file
files/valid/NAME.json      what a decoder must report for it
files/valid/NAME-K.png     the reference frame at the K-th listed time
files/invalid/NAME.stlr    a file that must be rejected
files/invalid.json         why each invalid file is invalid, and when it must be rejected
```

## Valid files

Each `NAME.json` holds:

| Field | Meaning |
|---|---|
| `about` | What the file tests |
| `version`, `tier`, `faststart` | Header facts |
| `entries` | Every index entry: `id`, `kind`, `length` (data bytes) |
| `timeline` | The timeline after parsing, in its version 2 form (version 1 files are converted; SPEC 2) |
| `captions` | Captions kept inside a version 1 timeline; empty for version 2 |
| `frame_count`, `runs` | Frames on the `fps` grid, and runs of identical frames as `[first, count]` |
| `frames` | Per listed time `t`: the draw list `frame` and `next_change` (the next time the frame may change, or null) |

A draw list is `{"scene": index or null, "base": {"bg": [r, g, b]} or {"prev": t}, "draws": [...]}`, where each
draw is `{"type": "picture", "id", "layer", "src", "dst", "opacity"}` or `{"type": "rect", "layer", "dst", "color",
"stroke"}`. `src` is the source window as fractions of the picture, `dst` is in canvas pixels, and a `prev` base
means "start from the frame at time `prev`" (a cross-fade).

Compare numbers with a tolerance of 1e-9, and key order doesn't matter. A renderer matches each reference frame at
45 dB PSNR or better; scaling filters may differ.

## Invalid files

`invalid.json` lists each file with a `stage`:

- `open`: opening the file must fail.
- `render`: the file may open, but drawing a frame that uses the broken picture must fail (and must not crash).

## Running the checks

```sh
cargo test -p stlr-conformance                               # the Rust decoder against the files
node bindings/js/build.js && node bindings/js/conformance.js # the WebAssembly decoder
cargo run -p stlr-conformance --bin generate                 # regenerate after changing the cases
```

The cases are defined in `src/lib.rs`. The files are generated, never edited by hand, and a test fails if they're out
of date.

## Robustness

`cargo test -p stlr-conformance --test robustness` damages these files in many ways (bit flips, boundary values in
header and index fields, truncation, damaged pictures, odd timeline values) and pushes each result through every
decoder entry point. Nothing may panic, hang or run out of memory. Set `STLR_MUTATIONS=1000000` for a long run.
The libFuzzer targets in [`../fuzz`](../fuzz) run the same checks with coverage guidance; CI runs them on every push
and for longer every night.
