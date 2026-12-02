//! Cross-check against files written by the Python prototype (kept outside this repository).
//! Run with:  STLR_PROTO_DIR=/path/to/folder/with/stlr/files cargo test -p stlr-format --test prototype
//! Without the variable the test is skipped.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use stlr_format::{Reader, Writer, TIMELINE_ID};

fn stlr_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            stlr_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "stlr") {
            out.push(p);
        }
    }
}

#[test]
fn prototype_files_open_and_rewrite_byte_for_byte() {
    let Some(dir) = std::env::var_os("STLR_PROTO_DIR") else {
        eprintln!("skipped: set STLR_PROTO_DIR to a folder of prototype .stlr files");
        return;
    };
    let mut files = Vec::new();
    stlr_files(Path::new(&dir), &mut files);
    assert!(!files.is_empty(), "no .stlr files under {dir:?}");
    for f in &files {
        let bytes = std::fs::read(f).unwrap();
        let mut r = Reader::open(Cursor::new(&bytes[..])).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        let mut w = Writer::new(r.tier()).with_version(r.version());
        w.timeline_compressed(r.read(TIMELINE_ID).unwrap());
        for e in r.entries().to_vec() {
            if e.id != TIMELINE_ID {
                w.add(e.id, e.kind, r.read(e.id).unwrap()).unwrap();
            }
        }
        assert!(w.to_bytes().unwrap() == bytes, "{}: rewrite differs", f.display());
        let t = r.timeline();
        println!(
            "{:<60} v{} tier {} {:>3} scenes {} tracks {} caption langs",
            f.display(),
            r.version(),
            r.tier(),
            t.visual.scenes.len(),
            t.tracks.len(),
            t.legacy.as_ref().map_or(0, |l| l.captions.len())
        );
    }
    println!("{} prototype files OK", files.len());
}
