//! Print what a .stlr file contains:  cargo run -p stlr-format --example info -- FILE.stlr

use stlr_format::Reader;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: info FILE.stlr")?;
    let r = Reader::open(std::fs::File::open(&path)?)?;
    let t = r.timeline();
    let [w, h] = t.visual.canvas;
    println!(
        "{path}: STLR v{} tier {}, {w}x{h} @ {} fps, {:.1} s, {} scenes",
        r.version(),
        r.tier(),
        t.visual.fps,
        t.visual.dur,
        t.visual.scenes.len()
    );
    for e in r.entries() {
        println!("  #{:<5} {:<5} {:>10} bytes @ {}", e.id, e.kind, e.len, e.offset);
    }
    for tr in &t.tracks {
        println!("  track #{} {} {} start {} s", tr.id, tr.kind, tr.mime, tr.start);
    }
    Ok(())
}
