//! The reference decoder against the conformance files, and the files against the generator.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use serde_json::Value;
use stlr_conformance::{expected, invalid_cases, psnr, valid_cases, MIN_PSNR};
use stlr_decode::{decode_picture, stlr_format::Kind, Decoder, Renderer};

fn files() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("files")
}

/// First place where two JSON values differ; numbers within 1e-9 are equal (README.md).
fn diff(a: &Value, b: &Value, at: &str) -> Option<String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap_or(f64::NAN), y.as_f64().unwrap_or(f64::NAN));
            ((x - y).abs() > 1e-9).then(|| format!("{at}: {x} vs {y}"))
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x
            .iter()
            .zip(y)
            .enumerate()
            .find_map(|(i, (p, q))| diff(p, q, &format!("{at}[{i}]"))),
        (Value::Object(x), Value::Object(y)) if x.len() == y.len() => x.iter().find_map(|(k, p)| {
            y.get(k)
                .map_or(Some(format!("{at}.{k}: missing")), |q| diff(p, q, &format!("{at}.{k}")))
        }),
        _ => (a != b).then(|| format!("{at}: {a} vs {b}")),
    }
}

const STALE: &str = "conformance files are out of date: run `cargo run -p stlr-conformance --bin generate`";

#[test]
fn valid_files_decode_as_expected() {
    let dir = files().join("valid");
    for c in valid_cases() {
        let bytes = std::fs::read(dir.join(format!("{}.stlr", c.name))).expect(STALE);
        assert_eq!(bytes, c.bytes, "{}: {STALE}", c.name);
        let want: Value =
            serde_json::from_slice(&std::fs::read(dir.join(format!("{}.json", c.name))).expect(STALE)).unwrap();
        let mut got = expected(&bytes, &c.times);
        got["about"] = want["about"].clone();
        if let Some(at) = diff(&got, &want, "") {
            panic!("{}: decoder output differs from {}.json at {at}", c.name, c.name);
        }

        let mut d = Decoder::open(Cursor::new(bytes)).unwrap();
        let mut r = Renderer::new();
        for (k, &t) in c.times.iter().enumerate() {
            let png = std::fs::read(dir.join(format!("{}-{k}.png", c.name))).expect(STALE);
            let reference = decode_picture(Kind::PNG, &png).unwrap();
            let frame = r.render(&mut d, t).unwrap();
            let q = psnr(&frame.pixels, &reference.pixels);
            assert!(q >= MIN_PSNR, "{} at {t} s: {q:.1} dB", c.name);
        }
    }
}

#[test]
fn invalid_files_are_rejected() {
    let manifest: Value = serde_json::from_slice(&std::fs::read(files().join("invalid.json")).expect(STALE)).unwrap();
    let cases = invalid_cases();
    assert_eq!(manifest.as_array().map(Vec::len), Some(cases.len()), "{STALE}");
    for c in cases {
        let bytes = std::fs::read(files().join(format!("invalid/{}.stlr", c.name))).expect(STALE);
        assert_eq!(bytes, c.bytes, "{}: {STALE}", c.name);
        let opened = Decoder::open(Cursor::new(bytes));
        match c.stage {
            "open" => assert!(opened.is_err(), "{} opened but must be rejected: {}", c.name, c.why),
            _ => {
                let mut d = opened.unwrap_or_else(|e| panic!("{} should open ({e})", c.name));
                assert!(
                    Renderer::new().render(&mut d, 0.5).is_err(),
                    "{} drew but must fail: {}",
                    c.name,
                    c.why
                );
            }
        }
    }
}
