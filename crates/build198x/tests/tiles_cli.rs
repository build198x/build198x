//! Build the same bank through the public CLI and check the native bytes and
//! reports against independent expectations.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use image::{Rgba, RgbaImage};

const BIN: &str = env!("CARGO_BIN_EXE_build198x");
const NES: &str = "nintendo-nes";
const PALETTES: &str = "\
    # The physical order comes from the slot names.\n\
    bg3 $0F $20 $17 $2A\n\
    bg2 $0F $21 $19 $2B\n\
    bg0 $0F $30 $16 $2B\n\
    bg1 $0F $30 $17 $2A\n\
    sp0 $0F $13 $16 $20\n\
    sp1 $0F $13 $16 $20\n\
    sp2 $0F $13 $16 $20\n\
    sp3 $0F $13 $16 $20\n";

struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("build198x-tiles-{}-{label}", std::process::id()));
        if dir.exists() {
            fs::remove_dir_all(&dir).expect("remove old scratch directory");
        }
        fs::create_dir(&dir).expect("make scratch directory");
        fs::write(dir.join("art.palettes"), PALETTES).expect("palette fixture");
        Self(dir)
    }

    fn save(&self, name: &str, image: &RgbaImage) {
        image.save(self.0.join(name)).expect("save PNG");
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(BIN)
            .args([
                "tiles",
                "--machine",
                NES,
                "--palettes",
                "art.palettes",
                "-o",
                "out",
                "--name",
                "art",
            ])
            .args(args)
            .current_dir(&self.0)
            .output()
            .expect("run tiles")
    }

    fn bytes(&self, name: &str) -> Vec<u8> {
        fs::read(self.0.join("out").join(name)).expect("read tile output")
    }

    fn report(&self) -> String {
        String::from_utf8(self.bytes("report.json")).expect("report is UTF-8")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove scratch dir");
    }
}

fn rgb(code: usize) -> Rgba<u8> {
    let c = common::palette_of(NES)[code];
    Rgba([c.r, c.g, c.b, 255])
}

fn assert_code(run: Output, code: i32, message: &str) {
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(code), "{stderr}");
    assert!(stderr.contains(message), "{stderr}");
}

#[test]
fn golden_font_and_bottom_row_share_a_bank() {
    let dir = Scratch::new("golden");
    let mut font = RgbaImage::from_pixel(16, 8, rgb(0x0f));
    // Identical glyph shapes must share the first tile, even when their
    // hardware whites were declared under different numeric codes.
    font.put_pixel(0, 0, rgb(0x20));
    font.put_pixel(8, 0, rgb(0x30));
    dir.save("font.png", &font);

    let mut screen = RgbaImage::from_pixel(256, 240, rgb(0x0f));
    screen.put_pixel(0, 0, rgb(0x30));
    screen.put_pixel(248, 232, rgb(0x21));
    dir.save("start.png", &screen);
    let args = ["--screen", "start.png", "--font", "font.png:Aa"];
    assert_code(dir.run(&args), 0, "");
    let mut chr = vec![0; 8192];
    chr[16] = 0x80; // white in slot 1
    assert_eq!(dir.bytes("art.chr"), chr);
    let mut nam = vec![0; 1024];
    nam[0] = 1;
    nam[959] = 1; // different RGB, same slot and pattern
    nam[1023] = 0b0000_1000; // last visible quadrant selects bg2
    assert_eq!(dir.bytes("start.nam"), nam);
    assert_eq!(
        dir.bytes("art.pal"),
        [
            0x0f, 0x30, 0x16, 0x2b, 0x0f, 0x30, 0x17, 0x2a, 0x0f, 0x21, 0x19, 0x2b, 0x0f, 0x20,
            0x17, 0x2a, 0x0f, 0x13, 0x16, 0x20, 0x0f, 0x13, 0x16, 0x20, 0x0f, 0x13, 0x16, 0x20,
            0x0f, 0x13, 0x16, 0x20
        ],
    );
    assert_eq!(
        dir.bytes("art.inc"),
        b"GLYPH_A = 1\nGLYPH_a = 1\nBG_TILE_COUNT = 2\nSPRITE_TILE_COUNT = 0\n",
    );
    let report = dir.report();
    assert!(report.contains(r#""background_tiles": 2"#));
    assert!(report.contains(r#""kind": "font", "cells": 2, "added": 1, "merged": 1"#));
    assert!(report.contains(r#""kind": "screen", "cells": 960, "added": 0, "merged": 960"#));
    assert!(
        report.contains(
            r#"{"region": {"x": 240, "y": 224, "width": 16, "height": 16}, "palette": 2}"#
        )
    );

    assert_code(dir.run(&args), 5, "already exists; use --force");
    assert_eq!(dir.report(), report);
    let forced = [args.as_slice(), &["--force"]].concat();
    assert_code(dir.run(&forced), 0, "");
    assert_eq!(dir.report(), report);
    assert_eq!(dir.bytes("start.nam"), nam);
}

#[test]
fn declares_the_exact_unencodable_pixel_and_preserves_old_outputs() {
    let dir = Scratch::new("pixels");
    let mut screen = RgbaImage::from_pixel(256, 240, rgb(0x0f));
    screen.put_pixel(1, 0, rgb(0x16));
    screen.put_pixel(2, 0, rgb(0x17));
    dir.save("art.png", &screen);
    let args = ["--screen", "art.png"];
    assert_code(
        dir.run(&args),
        4,
        "at pixel (2, 0): no single declared background palette covers this region",
    );
    let report = dir.report();
    assert!(report.contains(r#""pixel": {"x": 2, "y": 0}"#));
    assert!(report.contains(r#""region": {"x": 0, "y": 0, "width": 16, "height": 16}"#));
    assert!(report.contains(r#""nearest": {"palette": 0,"#));
    assert!(!dir.0.join("out/art.chr").exists());

    screen.put_pixel(2, 0, rgb(0x16));
    dir.save("art.png", &screen);
    let args = ["--screen", "art.png", "--force"];
    assert_code(dir.run(&args), 0, "");
    let valid_report = dir.report();
    let valid_chr = dir.bytes("art.chr");
    screen.put_pixel(8, 1, Rgba([1, 2, 3, 255]));
    dir.save("art.png", &screen);
    assert_code(dir.run(&args), 4, "at pixel (8, 1): pixel colour is absent");
    assert_eq!(dir.report(), valid_report);
    assert_eq!(dir.bytes("art.chr"), valid_chr);

    screen.put_pixel(8, 1, Rgba([0, 0, 0, 0]));
    dir.save("art.png", &screen);
    assert_code(
        dir.run(&args),
        4,
        "at pixel (8, 1): background pixels must be opaque",
    );
}

#[test]
fn refuses_a_full_bank_at_the_first_tile_that_does_not_fit() {
    let dir = Scratch::new("budget");
    let mut screen = RgbaImage::from_pixel(256, 240, rgb(0x0f));
    for tile in 1u16..=256 {
        let x = u32::from(tile % 32) * 8;
        let y = u32::from(tile / 32) * 8;
        for bit in 0..9 {
            if tile & (1 << bit) != 0 {
                screen.put_pixel(x + bit % 8, y + bit / 8, rgb(0x30));
            }
        }
    }
    dir.save("crowded.png", &screen);
    assert_code(
        dir.run(&["--screen", "crowded.png"]),
        4,
        "at pixel (0, 64): background tile budget exceeded (256 tiles)",
    );
    assert!(!dir.0.join("out/art.chr").exists());
}

#[test]
fn separates_usage_input_and_output_failures() {
    let dir = Scratch::new("errors");
    assert_code(dir.run(&[]), 2, "give at least one --font or --screen");
    assert_code(dir.run(&["--screen", "missing.png"]), 3, "cannot read PNG");
    fs::write(dir.0.join("bad.png"), "not a PNG").expect("write bad PNG");
    assert_code(dir.run(&["--screen", "bad.png"]), 3, "cannot decode PNG");
    dir.save("screen.png", &RgbaImage::from_pixel(8, 8, rgb(0x0f)));
    assert_code(
        dir.run(&["--screen", "screen.png"]),
        4,
        "expected a 256x240 screen",
    );
    assert_code(
        dir.run(&["--font", "screen.png:AB"]),
        4,
        "one 8x8 tile per declared character",
    );

    let args = ["--font", "screen.png:A"];
    let palettes = dir.0.join("art.palettes");
    fs::write(&palettes, PALETTES.replace("bg1 $0F", "bg1 $0E")).expect("change backdrop");
    assert_code(dir.run(&args), 4, "bg1 colour 0 must share the backdrop");
    fs::write(&palettes, PALETTES.replace("$2B", "$40")).expect("change colour");
    assert_code(dir.run(&args), 4, "outside the machine palette");
    fs::write(&palettes, PALETTES.replace("bg1", "bg3")).expect("duplicate palette");
    assert_code(dir.run(&args), 3, "duplicate palette bg3");
    fs::remove_file(&palettes).expect("remove palettes");
    assert_code(dir.run(&args), 3, "art.palettes");
    fs::write(palettes, PALETTES).expect("restore palettes");

    fs::create_dir(dir.0.join("out/art.pal")).expect("block an output");
    assert_code(
        dir.run(&["--font", "screen.png:A", "--force"]),
        5,
        "not a regular output file",
    );
    assert!(!dir.0.join("out/art.chr").exists());
}

#[test]
fn force_cannot_replace_an_input() {
    let dir = Scratch::new("alias");
    dir.save("font.png", &RgbaImage::from_pixel(8, 8, rgb(0x0f)));
    let output = dir.0.join("out");
    fs::create_dir(&output).expect("create destination");
    let alias = output.join(Path::new("art.pal"));
    fs::write(&alias, PALETTES).expect("palette collides with output");
    let result = Command::new(BIN)
        .args([
            "tiles",
            "--machine",
            NES,
            "--palettes",
            "out/art.pal",
            "-o",
            "out",
            "--name",
            "art",
            "--force",
            "--font",
            "font.png:A",
        ])
        .current_dir(&dir.0)
        .output()
        .expect("run tiles");
    assert_code(result, 5, "aliases an input");
    assert_eq!(
        fs::read_to_string(alias).expect("input preserved"),
        PALETTES
    );
    assert!(!output.join("art.chr").exists());
}

#[test]
fn tiles_is_listed_in_top_level_help() {
    let stdout = |args: &[&str]| {
        let run = Command::new(BIN).args(args).output().expect("run help");
        assert!(run.status.success());
        String::from_utf8(run.stdout).expect("help is UTF-8")
    };
    assert!(stdout(&["--help"]).contains("tiles --machine"));
    assert!(!stdout(&["image", "descale", "--help"]).contains("tiles --machine"));
    assert!(stdout(&["tiles", "--help"]).contains("--font <png>:<chars>"));
}
