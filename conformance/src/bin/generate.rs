//! Writes the conformance files: `cargo run -p stlr-conformance --bin generate`.
//!
//!   files/valid/NAME.stlr      a valid file
//!   files/valid/NAME.json      what a decoder must report (README.md explains the fields)
//!   files/valid/NAME-K.png     the reference frame at times[K]
//!   files/invalid/NAME.stlr    a file to reject
//!   files/invalid.json         [{file, stage, why}]

use std::path::Path;

use serde_json::json;
use stlr_conformance::{expected, frame_png, invalid_cases, reference_frame, valid_cases};

fn main() -> std::io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("files");
    let (valid, invalid) = (root.join("valid"), root.join("invalid"));
    for d in [&valid, &invalid] {
        if d.exists() {
            std::fs::remove_dir_all(d)?;
        }
        std::fs::create_dir_all(d)?;
    }
    let mut total = 0usize;
    for c in valid_cases() {
        let mut exp = expected(&c.bytes, &c.times);
        exp["about"] = json!(c.about);
        std::fs::write(valid.join(format!("{}.stlr", c.name)), &c.bytes)?;
        std::fs::write(
            valid.join(format!("{}.json", c.name)),
            serde_json::to_string_pretty(&exp)? + "\n",
        )?;
        for (k, &t) in c.times.iter().enumerate() {
            std::fs::write(
                valid.join(format!("{}-{k}.png", c.name)),
                frame_png(&reference_frame(&c.bytes, t)),
            )?;
        }
        total += c.bytes.len();
    }
    let mut manifest = Vec::new();
    for c in invalid_cases() {
        std::fs::write(invalid.join(format!("{}.stlr", c.name)), &c.bytes)?;
        manifest.push(json!({"file": format!("invalid/{}.stlr", c.name), "stage": c.stage, "why": c.why}));
        total += c.bytes.len();
    }
    std::fs::write(
        root.join("invalid.json"),
        serde_json::to_string_pretty(&manifest)? + "\n",
    )?;
    println!(
        "{}: {} valid, {} invalid files ({total} bytes of .stlr)",
        root.display(),
        valid_cases().len(),
        manifest.len()
    );
    Ok(())
}
