//! Damaged files never panic, hang or exhaust memory: every conformance file mutated many ways, each result pushed
//! through every decoder entry point. Runs on stable Rust on any OS; the libFuzzer targets in `fuzz/` go further.
//! More rounds: `STLR_MUTATIONS=100000 cargo test --release -p stlr-conformance --test robustness`.

use std::time::Instant;

use stlr_conformance::{exercise, invalid_cases, mutate, valid_cases, Rng};

#[test]
fn mutated_files_are_handled() {
    let rounds: usize = std::env::var("STLR_MUTATIONS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1500);
    let valid: Vec<Vec<u8>> = valid_cases().into_iter().map(|c| c.bytes).collect();
    let mut seeds: Vec<Vec<u8>> = valid.iter().cycle().take(valid.len() * 4).cloned().collect();
    seeds.extend(
        invalid_cases()
            .into_iter()
            .filter(|c| c.bytes.len() < 1 << 20)
            .map(|c| c.bytes),
    );
    let mut rng = Rng(0x5eed_571a);
    let started = Instant::now();
    let (mut slowest, mut opened) = ((0.0f64, 0usize), 0usize);
    for i in 0..rounds {
        let seed = &seeds[i % seeds.len()];
        let mut f = mutate(seed, &mut rng);
        if rng.below(4) == 0 {
            f = mutate(&f, &mut rng); // a second change on top
        }
        let t = Instant::now();
        opened += usize::from(exercise(&f));
        let s = t.elapsed().as_secs_f64();
        if s > slowest.0 {
            slowest = (s, i);
        }
    }
    eprintln!(
        "{rounds} mutated files ({opened} still opened and were drawn) in {:.1} s; slowest {:.3} s (round {})",
        started.elapsed().as_secs_f64(),
        slowest.0,
        slowest.1
    );
    assert!(
        slowest.0 < 5.0,
        "round {} took {:.1} s: a slow input",
        slowest.1,
        slowest.0
    );
}
