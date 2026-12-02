//! Any bytes as the timeline JSON of an otherwise well-formed file (versions 1 and 2), so every input reaches the
//! timeline rules and drawing instead of stopping at the container checks.
#![no_main]

use stlr_conformance::{entry, zlib, Raw, QUAD_JPG, QUAD_WEBP};

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let Some((&version, json)) = data.split_first() else { return };
    let entries = || {
        vec![
            entry(1, b"jpg ", QUAD_JPG),
            entry(2, b"webp", QUAD_WEBP),
            entry(3, b"trak", b"WEBVTT\n"),
            entry(9, b"m4a ", b"audio"),
        ]
    };
    let raw = Raw {
        version: if version & 1 == 0 { 2 } else { 1 },
        tier: 1,
        faststart: true,
        timeline: zlib(json),
        entries: entries(),
        unknown_chunk: false,
    };
    stlr_conformance::exercise(&raw.bytes());
});
