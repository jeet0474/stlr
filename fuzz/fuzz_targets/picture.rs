//! Any bytes as a stored picture (first byte picks JPEG, PNG or WebP): size checks before decoding, the decoders.
#![no_main]

use stlr_decode::{decode_picture, stlr_format::Kind};

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let Some((&k, bytes)) = data.split_first() else { return };
    let kind = [Kind::JPG, Kind::PNG, Kind::WEBP][usize::from(k % 3)];
    if let Ok(p) = decode_picture(kind, bytes) {
        assert_eq!(p.pixels.len(), (p.width * p.height * u32::from(p.channels)) as usize);
    }
});
