//! `build198x image sprite` on the shared Spectrum fixtures.
//!
//! The CLI must write exactly the bytes the library's `encode_sprite`
//! returns, and the committed goldens under
//! `tests/fixtures/golden/image-sprite/` hold those bytes for
//! @build198x/web's own test to match. Run with `UPDATE_GOLDEN=1` to rewrite
//! the goldens after a deliberate, reviewed change.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use build198x_image_lint::{Pixels, SpriteOptions, encode_sprite};

const BIN: &str = env!("CARGO_BIN_EXE_build198x");
const ZX: &str = "sinclair-zx-spectrum";

fn fixtures() -> PathBuf {
    common::fixtures().join("image-lint").join(ZX)
}

/// A fresh directory for one test's outputs.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "build198x-image-sprite-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

fn sprite(out: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .args(["image", "sprite", "--machine", ZX, "-o"])
        .arg(out)
        .args(args)
        .current_dir(fixtures())
        .output()
        .expect("run CLI")
}

fn rgba(name: &str) -> image::RgbaImage {
    image::open(fixtures().join(name))
        .expect("fixture")
        .to_rgba8()
}

fn pixels(image: &image::RgbaImage) -> Pixels<'_> {
    Pixels {
        width: image.width(),
        height: image.height(),
        rgba: image.as_raw(),
    }
}

fn read(dir: &Path, name: &str) -> Vec<u8> {
    std::fs::read(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[test]
fn the_cli_writes_what_the_encoder_returns() {
    let dir = scratch("reference");
    let out = sprite(
        &dir.join("jar"),
        &["reference.png", "--mask", "reference-mask.png"],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let (art, mask) = (rgba("reference.png"), rgba("reference-mask.png"));
    let options = SpriteOptions {
        mask: Some(pixels(&mask)),
        ..SpriteOptions::default()
    };
    let encoded = encode_sprite(ZX, pixels(&art), &options).expect("encodes");
    let frame = &encoded.frames[0];
    let (bitmap, masks, attributes) = (
        read(&dir, "jar.bin"),
        read(&dir, "jar.mask.bin"),
        read(&dir, "jar.attr.bin"),
    );
    assert_eq!(bitmap, frame.bitmap);
    assert_eq!(Some(&masks), frame.mask.as_ref());
    assert_eq!(attributes, frame.attributes);

    // By hand, from the jar's art: row 1 is `.....######.....`, its lid.
    assert_eq!(&bitmap[2..4], [0b0000_0111, 0b1110_0000]);
    // Every cell is bright cyan (13 = BRIGHT 5) on black.
    assert_eq!(attributes, [0b01_000_101; 4]);
    // The mask is black exactly under the shape.
    assert!(
        bitmap
            .iter()
            .zip(&masks)
            .all(|(b, m)| b & m == 0 && (b | m) == 0xFF)
    );

    common::assert_golden("image-sprite/sinclair-zx-spectrum/reference.bin", &bitmap);
    common::assert_golden(
        "image-sprite/sinclair-zx-spectrum/reference.mask.bin",
        &masks,
    );
    common::assert_golden(
        "image-sprite/sinclair-zx-spectrum/reference.attr.bin",
        &attributes,
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_sheet_writes_each_block_for_every_frame_in_order() {
    let dir = scratch("sheet");
    let out = sprite(&dir.join("ball"), &["alternative.png", "--frame", "8x8"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let art = rgba("alternative.png");
    let options = SpriteOptions {
        frame: Some((8, 8)),
        ..SpriteOptions::default()
    };
    let encoded = encode_sprite(ZX, pixels(&art), &options).expect("encodes");
    assert_eq!(encoded.frames.len(), 4);
    let bitmap: Vec<u8> = encoded
        .frames
        .iter()
        .flat_map(|f| f.bitmap.clone())
        .collect();
    assert_eq!(read(&dir, "ball.bin"), bitmap);
    // The ball's quarters are red, yellow, green and magenta, read across
    // and then down.
    let inks: Vec<u8> = read(&dir, "ball.attr.bin").iter().map(|a| a & 7).collect();
    assert_eq!(inks, [2, 6, 4, 3]);
    assert!(!dir.join("ball.mask.bin").exists(), "no mask asked for");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn art_the_machine_cannot_show_is_refused_and_nothing_written() {
    let dir = scratch("refused");
    let out = sprite(&dir.join("clash"), &["wrong-clash.png"]);
    assert_eq!(out.status.code(), Some(4));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("wrong-clash.png:cell 0,0: cell-colours"),
        "{err}"
    );
    assert!(!dir.join("clash.bin").exists());

    let gap = sprite(
        &dir.join("gap"),
        &["reference.png", "--mask", "wrong-mask-gap.png"],
    );
    assert_eq!(gap.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&gap.stderr).contains("mask-gap"));

    let frame = sprite(&dir.join("frame"), &["reference.png", "--frame", "12x16"]);
    assert_eq!(frame.status.code(), Some(4));
    assert!(!dir.join("frame.bin").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn outputs_are_kept_unless_forced() {
    let dir = scratch("force");
    let target = dir.join("jar");
    assert_eq!(sprite(&target, &["reference.png"]).status.code(), Some(0));
    std::fs::write(dir.join("jar.attr.bin"), b"keep").expect("write");
    assert_eq!(sprite(&target, &["reference.png"]).status.code(), Some(5));
    assert_eq!(read(&dir, "jar.attr.bin"), b"keep");
    assert_eq!(
        sprite(&target, &["reference.png", "--force"]).status.code(),
        Some(0)
    );
    assert_eq!(read(&dir, "jar.attr.bin").len(), 4);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn bad_arguments_and_unreadable_images_have_their_own_codes() {
    let dir = scratch("args");
    let out = dir.join("x");
    assert_eq!(sprite(&out, &["missing.png"]).status.code(), Some(3));
    assert_eq!(sprite(&out, &["cases.json"]).status.code(), Some(3));
    assert_eq!(sprite(&out, &[]).status.code(), Some(2), "no image");
    assert_eq!(
        sprite(&out, &["reference.png", "alternative.png"])
            .status
            .code(),
        Some(2),
        "two images"
    );
    assert_eq!(
        sprite(&out, &["reference.png", "--frame", "8"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        sprite(&out, &["reference.png", "--profile", "hardware"])
            .status
            .code(),
        Some(2)
    );
    let no_output = Command::new(BIN)
        .args(["image", "sprite", "--machine", ZX, "reference.png"])
        .current_dir(fixtures())
        .output()
        .expect("run CLI");
    assert_eq!(no_output.status.code(), Some(2), "no -o");
    let c64 = Command::new(BIN)
        .args(["image", "sprite", "--machine", "commodore-c64", "-o"])
        .arg(&out)
        .arg("reference.png")
        .current_dir(fixtures())
        .output()
        .expect("run CLI");
    assert_eq!(c64.status.code(), Some(2), "no sprite profile");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn help_names_every_block() {
    let out = Command::new(BIN)
        .args(["image", "sprite", "--help"])
        .output()
        .expect("run CLI");
    let help = String::from_utf8_lossy(&out.stdout);
    for block in [
        "<name>.bin",
        "<name>.mask.bin",
        "<name>.attr.bin",
        "--frame",
    ] {
        assert!(help.contains(block), "{block} missing from: {help}");
    }
}
