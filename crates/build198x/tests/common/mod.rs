//! Shared helpers for the integration tests: fixture paths, golden
//! byte-fixture comparison, and palette lookup.

#![allow(dead_code)] // Each test target uses a subset of these helpers.

use std::path::PathBuf;

use mediaspec198x::Rgb;

/// The pinned default palette interpretation's colours for a machine.
pub fn palette_of(machine: &str) -> &'static [Rgb] {
    mediaspec198x::machine(machine)
        .expect("machine exists")
        .default_palette()
        .expect("default palette pinned")
        .colours
}

/// Root of the test fixture tree.
pub fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// Assert `actual` matches the frozen golden fixture `name` byte-for-byte.
///
/// Run with `UPDATE_GOLDEN=1` to (re)write the fixture instead of comparing
/// — only for deliberate, reviewed regeneration.
pub fn assert_golden(name: &str, actual: &[u8]) {
    let path = fixtures().join("golden").join(name);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        let parent = path.parent().expect("golden fixture path has a parent");
        std::fs::create_dir_all(parent).expect("create golden fixture dir");
        std::fs::write(&path, actual).expect("write golden fixture");
        eprintln!("UPDATE_GOLDEN: wrote {}", path.display());
        return;
    }
    let expected = std::fs::read(&path).unwrap_or_else(|e| {
        panic!(
            "missing golden fixture {}: {e}; run with UPDATE_GOLDEN=1 to create it",
            path.display()
        )
    });
    if expected != actual {
        let first_diff = expected
            .iter()
            .zip(actual.iter())
            .position(|(a, b)| a != b)
            .unwrap_or_else(|| expected.len().min(actual.len()));
        panic!(
            "golden mismatch for {name}: expected {} bytes, got {} bytes, first difference at offset {first_diff}",
            expected.len(),
            actual.len()
        );
    }
}
