//! Fuzz harnesses for `tagged-base64`. Each target module exposes a plain
//! `run(&[u8])` called by its `fuzz_targets/<name>.rs` binary and by a
//! `#[test]` that replays `seeds/<name>/` and `regressions/<name>/`.

pub mod binary;
pub mod parse;
pub mod seeds;
pub mod structured;
pub mod tagged;

use std::{fs, io::ErrorKind, path::PathBuf};

/// Directory of committed seed inputs for `target`.
pub fn seed_dir(target: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("seeds")
        .join(target)
}

/// Directory of committed crash inputs for `target`, each a regression test.
pub fn regression_dir(target: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("regressions")
        .join(target)
}

/// Calls `run` on every file in the seed and regression directories of
/// `target`. Panics if there are no seeds, so a missing `cargo run --example
/// seed` fails the test. A missing regression directory means no regressions;
/// any other error reading it panics.
pub fn replay_seeds(target: &str, run: fn(&[u8])) {
    let seeds = fs::read_dir(seed_dir(target))
        .expect("seed directory missing, run `cargo run --example seed`");
    let dir = regression_dir(target);
    let regressions = match fs::read_dir(&dir) {
        Ok(entries) => Some(entries),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => panic!("reading {}: {e}", dir.display()),
    };
    let mut count = 0;
    for entry in seeds.chain(regressions.into_iter().flatten()) {
        let path = entry.expect("reading directory entry").path();
        let data = fs::read(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
        run(&data);
        count += 1;
    }
    assert!(count > 0, "no seeds for {target}");
}
