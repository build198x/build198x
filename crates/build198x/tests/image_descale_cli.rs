//! `build198x image descale` on the shared fixtures.
//!
//! `fixtures/image-descale/` holds the Spectrum lint's `reference.png` (a
//! 16 × 16 jar) enlarged 4× with nearest-neighbour; the same with three
//! stray pixels, one in each of three blocks, as a lossy save leaves; and
//! the enlargement with one extra column, so it isn't whole blocks.
//! @build198x/web's test reads the same files.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_build198x");

fn fixtures() -> PathBuf {
    common::fixtures().join("image-descale")
}

fn reference() -> PathBuf {
    common::fixtures()
        .join("image-lint")
        .join("sinclair-zx-spectrum")
        .join("reference.png")
}

/// A fresh directory for one test's outputs.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "build198x-image-descale-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

fn descale(input: &str, out: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .args(["image", "descale", input, "-o"])
        .arg(out)
        .args(args)
        .current_dir(fixtures())
        .output()
        .expect("run CLI")
}

fn rgba(path: &Path) -> image::RgbaImage {
    image::open(path).expect("image").to_rgba8()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn an_enlargement_comes_back_as_the_original_pixels() {
    let dir = scratch("detect");
    let out_png = dir.join("jar.png");
    let out = descale("reference-4x.png", &out_png, &[]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(rgba(&out_png), rgba(&reference()));
    assert!(stdout(&out).contains("64x64 at 4x4"), "{}", stdout(&out));

    // A known size gives the same pixels.
    let sized = dir.join("sized.png");
    let out = descale("reference-4x.png", &sized, &["--size", "16x16"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(rgba(&sized), rgba(&reference()));
}

#[test]
fn stray_pixels_are_refused_unless_most_common_is_asked_for() {
    let dir = scratch("noisy");
    let out_png = dir.join("jar.png");
    let out = descale("reference-4x-noisy.png", &out_png, &["--scale", "4"]);
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("3 blocks hold more than one colour"),
        "{}",
        stderr(&out)
    );
    assert!(!out_png.exists(), "a refused image writes nothing");

    let out = descale(
        "reference-4x-noisy.png",
        &out_png,
        &["--scale", "4", "--mixed", "most-common", "--format", "json"],
    );
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(rgba(&out_png), rgba(&reference()));
    assert!(
        stdout(&out).contains(r#""width":16,"height":16,"scale":[4,4],"mixed_blocks":3"#),
        "{}",
        stdout(&out)
    );
}

#[test]
fn detection_cannot_see_through_stray_pixels() {
    let dir = scratch("noisy-detect");
    let out = descale(
        "reference-4x-noisy.png",
        &dir.join("jar.png"),
        &["--format", "json"],
    );
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert!(
        stdout(&out).contains(r#""refused":"not-enlarged","width":64,"height":64"#),
        "{}",
        stdout(&out)
    );
}

#[test]
fn an_image_that_is_not_whole_blocks_is_refused() {
    let dir = scratch("odd");
    let out = descale(
        "reference-4x-plus-one.png",
        &dir.join("jar.png"),
        &["--size", "16x16", "--format", "json"],
    );
    assert_eq!(out.status.code(), Some(4), "{}", stderr(&out));
    assert!(
        stdout(&out).contains(r#""refused":"not-whole","width":65,"height":64,"size":[16,16]"#),
        "{}",
        stdout(&out)
    );
}

#[test]
fn existing_outputs_and_the_input_are_kept() {
    let dir = scratch("clobber");
    let out_png = dir.join("jar.png");
    std::fs::write(&out_png, b"keep").unwrap();
    let out = descale("reference-4x.png", &out_png, &[]);
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(std::fs::read(&out_png).unwrap(), b"keep");
    let out = descale("reference-4x.png", &out_png, &["--force"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));

    let input = fixtures().join("reference-4x.png");
    let before = std::fs::read(&input).unwrap();
    let out = descale("reference-4x.png", &input, &["--force"]);
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(std::fs::read(&input).unwrap(), before);
}

#[test]
fn bad_flags_are_usage_errors() {
    let dir = scratch("usage");
    let out_png = dir.join("jar.png");
    for args in [
        &["--scale", "0"][..],
        &["--scale", "4", "--size", "16x16"],
        &["--size", "16"],
        &["--mixed", "average"],
    ] {
        let out = descale("reference-4x.png", &out_png, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {}", stderr(&out));
    }
    let out = descale("missing.png", &out_png, &[]);
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
}
