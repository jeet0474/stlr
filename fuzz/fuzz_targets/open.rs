//! Any bytes as a whole .stlr file: container, timeline, draw lists, frames.
#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    stlr_conformance::exercise(data);
});
