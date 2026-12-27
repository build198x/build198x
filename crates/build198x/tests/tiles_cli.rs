//! Build the same bank through the public CLI and check the native bytes and
//! reports against independent expectations.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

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

    fn encode_command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        command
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
            .current_dir(&self.0);
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.encode_command(args).output().expect("run tiles")
    }

    fn decode(&self, args: &[&str]) -> Output {
        Command::new(BIN)
            .args([
                "tiles",
                "decode",
                "--machine",
                NES,
                "--chr",
                "out/art.chr",
                "--palettes",
                "out/art.pal",
                "-o",
                "decoded",
            ])
            .args(args)
            .current_dir(&self.0)
            .output()
            .expect("decode tiles")
    }

    fn picture(&self, name: &str) -> RgbaImage {
        image::open(self.0.join(name))
            .expect("read picture")
            .to_rgba8()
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
    let args = [
        "--screen",
        "start.png",
        "--font",
        "font.png:Aa",
        "--preview",
        "preview.png",
    ];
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

    assert_eq!(dir.picture("preview.png"), screen);
    assert_code(dir.decode(&["--screen", "out/start.nam"]), 0, "");
    assert_eq!(dir.picture("decoded/start.png"), screen);
    let palettes =
        fs::read_to_string(dir.0.join("decoded/palettes.txt")).expect("decoded palettes");
    assert!(palettes.contains("bg3 $0F $20 $17 $2A"));
    assert!(palettes.contains("bg0 $0F $30 $16 $2B"));
    let roundtrip = Command::new(BIN)
        .args([
            "tiles",
            "--machine",
            NES,
            "--palettes",
            "decoded/palettes.txt",
            "--screen",
            "decoded/start.png",
            "--font",
            "font.png:Aa",
            "-o",
            "roundtrip",
            "--name",
            "art",
        ])
        .current_dir(&dir.0)
        .output()
        .expect("reconvert decoded screen");
    assert_code(roundtrip, 0, "");
    for name in ["art.chr", "art.pal", "start.nam"] {
        assert_eq!(
            fs::read(dir.0.join("roundtrip").join(name)).expect("roundtrip output"),
            dir.bytes(name)
        );
    }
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
    let top = stdout(&["--help"]);
    assert!(top.contains("tiles --machine"));
    assert!(top.contains("tiles decode --machine"));
    assert!(!stdout(&["image", "descale", "--help"]).contains("tiles --machine"));
    let encode = stdout(&["tiles", "--help"]);
    for flag in ["--font <png>:<chars>", "--preview <path.png>", "--watch"] {
        assert!(encode.contains(flag), "{encode}");
    }
    let decode = stdout(&["tiles", "decode", "--help"]);
    assert!(decode.starts_with("usage: build198x tiles decode"));
    assert!(decode.contains("--block-columns N"));
    assert!(decode.contains("palettes.txt"));
    assert_code(
        Command::new(BIN)
            .args(["tiles", "decode"])
            .output()
            .expect("run decode"),
        2,
        "usage: build198x tiles decode",
    );
}

fn two_sprite_palettes(dir: &Scratch) {
    fs::write(
        dir.0.join("art.palettes"),
        PALETTES.replace("sp1 $0F $13 $16 $20", "sp1 $0F $17 $19 $21"),
    )
    .expect("declare a distinct second sprite palette");
}

#[test]
fn tall_sprites_keep_pairs_aligned_and_reuse_flipped_cells() {
    let dir = Scratch::new("tall-sprites");
    two_sprite_palettes(&dir);
    let mut sheet = RgbaImage::from_pixel(32, 16, Rgba([1, 2, 3, 0]));
    sheet.put_pixel(0, 1, rgb(0x13));
    sheet.put_pixel(5, 15, rgb(0x20));
    sheet.put_pixel(8, 14, rgb(0x17));
    sheet.put_pixel(13, 0, rgb(0x21));
    sheet.put_pixel(23, 14, rgb(0x13));
    sheet.put_pixel(18, 0, rgb(0x20));
    sheet.put_pixel(24, 0, rgb(0x16));
    dir.save("tall.png", &sheet);
    assert_code(
        dir.run(&[
            "--sprites",
            "tall.png",
            "--sprite-size",
            "8x16",
            "--preview",
            "tall-preview.png",
        ]),
        0,
        "",
    );

    for pixel in sheet.pixels_mut().filter(|pixel| pixel.0[3] == 0) {
        *pixel = Rgba([0, 0, 0, 0]);
    }
    assert_eq!(dir.picture("tall-preview.png"), sheet);

    let mut expected = vec![0; 8192];
    expected[4096 + 1] = 0x80;
    expected[4112 + 7] = 0x04;
    expected[4112 + 15] = 0x04;
    expected[4128 + 8] = 0x80;
    assert_eq!(dir.bytes("art.chr"), expected);
    assert_eq!(
        dir.bytes("art.inc"),
        b"BG_TILE_COUNT = 1\nSPRITE_TILE_COUNT = 4\n"
    );
    let report = dir.report();
    assert!(report.contains(r#""width": 8, "height": 16, "pattern_bank": 1, "tiles_used": 4, "tile_capacity": 256, "per_scanline": 8, "per_screen": 64"#));
    assert!(report.contains(r#""added_tiles": 4, "merged_tiles": 4"#));
    assert!(report.contains(r#""x": 8, "y": 0, "width": 8, "height": 16}, "tile": 0, "palette": 1, "flip_horizontal": false, "flip_vertical": true"#));
    assert!(report.contains(r#""x": 16, "y": 0, "width": 8, "height": 16}, "tile": 0, "palette": 0, "flip_horizontal": true, "flip_vertical": true"#));
    assert!(report.contains(r#""x": 24, "y": 0, "width": 8, "height": 16}, "tile": 2, "palette": 0, "flip_horizontal": false, "flip_vertical": false"#));
}

#[test]
fn short_sprites_keep_their_own_bank_and_share_patterns_between_sheets() {
    let dir = Scratch::new("short-sprites");
    two_sprite_palettes(&dir);
    let mut sheet = RgbaImage::from_pixel(8, 8, Rgba([0xff, 0xff, 0xff, 0]));
    sheet.put_pixel(0, 0, rgb(0x13));
    dir.save("sprite.png", &sheet);
    sheet.put_pixel(0, 0, rgb(0x17));
    dir.save("other.png", &sheet);
    let mut background = RgbaImage::from_pixel(256, 240, rgb(0x0f));
    background.put_pixel(0, 0, rgb(0x30));
    dir.save("background.png", &background);
    assert_code(
        dir.run(&[
            "--sprites",
            "sprite.png",
            "--screen",
            "background.png",
            "--sprites",
            "other.png",
        ]),
        0,
        "",
    );
    let mut chr = vec![0; 8192];
    chr[16] = 0x80;
    chr[4096] = 0x80;
    assert_eq!(dir.bytes("art.chr"), chr);
    assert_eq!(dir.bytes("background.nam")[0], 1);
    let report = dir.report();
    assert!(report.contains(r#""source": "other.png", "added_tiles": 0, "merged_tiles": 1"#));
    assert!(
        report.contains(
            r#""tile": 0, "palette": 1, "flip_horizontal": false, "flip_vertical": false"#
        )
    );
}

#[test]
fn sprite_refusals_cover_dimensions_transparency_and_the_whole_palette_cell() {
    let dir = Scratch::new("sprite-refusals");
    two_sprite_palettes(&dir);
    let mut sheet = RgbaImage::from_pixel(8, 16, Rgba([11, 22, 33, 0]));
    sheet.put_pixel(0, 0, rgb(0x13));
    sheet.put_pixel(0, 8, rgb(0x17));
    dir.save("sprite.png", &sheet);
    let tall = ["--sprites", "sprite.png", "--sprite-size", "8x16"];
    assert_code(
        dir.run(&tall),
        4,
        "at pixel (0, 8): no single declared sprite palette covers this cell",
    );
    let report = dir.report();
    assert!(report.contains(r#""region": {"x": 0, "y": 0, "width": 8, "height": 16}"#));
    assert!(report.contains(r#""nearest": {"palette": 0,"#));
    assert!(!dir.0.join("out/art.chr").exists());

    sheet.put_pixel(0, 8, rgb(0x0f));
    dir.save("sprite.png", &sheet);
    assert_code(
        dir.run(&tall),
        4,
        "opaque pixel colour is absent from the visible sprite palette entries",
    );
    sheet.put_pixel(0, 8, Rgba([0, 0, 0, 128]));
    dir.save("sprite.png", &sheet);
    assert_code(
        dir.run(&tall),
        4,
        "sprite pixels must be opaque or fully transparent",
    );
    let bad_size = ["--sprites", "sprite.png", "--sprite-size", "8x32"];
    assert_code(dir.run(&bad_size), 2, "unsupported sprite size 8x32");
    dir.save("sprite.png", &RgbaImage::new(8, 8));
    assert_code(dir.run(&tall), 4, "must be a grid of 8x16 cells");
}

#[test]
fn tall_sprite_budget_counts_tiles_in_aligned_pairs() {
    let dir = Scratch::new("sprite-budget");
    let mut sheet = RgbaImage::new(8 * 129, 16);
    for i in 0..129u32 {
        let x = i * 8;
        // The corner marker makes every cell asymmetric under either flip.
        sheet.put_pixel(x, 0, rgb(0x16));
        for bit in 0..8 {
            if i & (1 << bit) != 0 {
                sheet.put_pixel(x + 1 + bit % 4, 2 + bit / 4, rgb(0x13));
            }
        }
    }
    dir.save("bank.png", &sheet);
    assert_code(
        dir.run(&["--sprites", "bank.png", "--sprite-size", "8x16"]),
        4,
        "at pixel (1024, 0): sprite tile budget exceeded (256 tiles)",
    );
    assert!(!dir.0.join("out/art.chr").exists());
}

#[test]
fn blocks_record_four_tiles_in_reading_order_after_fonts_and_screens() {
    let dir = Scratch::new("blocks");
    let mut font = RgbaImage::from_pixel(8, 8, rgb(0x0f));
    font.put_pixel(0, 0, rgb(0x30));
    dir.save("font.png", &font);
    let mut screen = RgbaImage::from_pixel(256, 240, rgb(0x0f));
    screen.put_pixel(1, 0, rgb(0x30));
    dir.save("screen.png", &screen);
    let mut blocks = RgbaImage::from_pixel(32, 32, rgb(0x0f));
    for (x, y, colour) in [
        (0, 0, 0x30),
        (8, 0, 0x16),
        (0, 8, 0x2b),
        (16, 0, 0x21),
        (24, 0, 0x19),
        (16, 8, 0x2b),
        (0, 16, 0x17),
        (8, 24, 0x2a),
    ] {
        blocks.put_pixel(x, y, rgb(colour));
    }
    dir.save("stage.png", &blocks);
    assert_code(
        dir.run(&[
            "--blocks",
            "stage.png",
            "--screen",
            "screen.png",
            "--font",
            "font.png:A",
        ]),
        0,
        "",
    );
    assert_eq!(
        dir.bytes("stage.blk"),
        [1, 3, 4, 0, 0, 1, 3, 4, 0, 2, 3, 0, 0, 4, 1, 0, 0, 0, 0, 0,]
    );
    assert_eq!(dir.bytes("screen.nam")[0], 2);
    assert_eq!(dir.bytes("art.inc"), b"GLYPH_A = 1\nBLOCK_STAGE_0 = 0\nBLOCK_STAGE_1 = 1\nBLOCK_STAGE_2 = 2\nBLOCK_STAGE_3 = 3\nBLOCK_STAGE_COUNT = 4\nBLOCK_STAGE_WIDTH = 16\nBLOCK_STAGE_HEIGHT = 16\nBLOCK_STAGE_RECORDS_PER_BLOCK = 1\nBG_TILE_COUNT = 5\nSPRITE_TILE_COUNT = 0\n");
    assert!(
        dir.report()
            .contains(r#""kind": "blocks", "cells": 16, "added": 2, "merged": 14"#)
    );
}

#[test]
fn blocks_refuse_palette_conflicts_and_partial_cells() {
    let dir = Scratch::new("block-refusals");
    let mut blocks = RgbaImage::from_pixel(16, 16, rgb(0x0f));
    blocks.put_pixel(0, 0, rgb(0x16));
    blocks.put_pixel(8, 8, rgb(0x17));
    dir.save("stage.png", &blocks);
    let args = ["--blocks", "stage.png"];
    assert_code(
        dir.run(&args),
        4,
        "at pixel (8, 8): no single declared background palette covers this region",
    );
    assert!(
        dir.report()
            .contains(r#""region": {"x": 0, "y": 0, "width": 16, "height": 16}"#)
    );
    assert!(!dir.0.join("out/stage.blk").exists());
    dir.save("stage.png", &RgbaImage::from_pixel(8, 16, rgb(0x0f)));
    assert_code(
        dir.run(&args),
        4,
        "block sheet 8x16 must be a grid of 16x16 blocks",
    );
}

#[test]
fn larger_blocks_group_native_records_before_the_next_logical_block() {
    let dir = Scratch::new("large-blocks");
    let mut sheet = RgbaImage::from_pixel(64, 32, rgb(0x0f));
    for i in 0..8 {
        let colour = if i % 2 == 0 { 0x30 } else { 0x21 };
        sheet.put_pixel(i % 4 * 16 + i, i / 4 * 16, rgb(colour));
    }
    dir.save("stage.png", &sheet);
    assert_code(
        dir.run(&[
            "--blocks",
            "stage.png",
            "--block-size",
            "32x32",
            "--preview",
            "out/stage-preview.png",
        ]),
        0,
        "",
    );
    assert_eq!(dir.picture("out/stage-preview.png"), sheet);
    assert_code(
        dir.decode(&[
            "--blocks",
            "out/stage.blk",
            "--block-size",
            "32x32",
            "--block-columns",
            "2",
        ]),
        0,
        "",
    );
    assert_eq!(dir.picture("decoded/stage.png"), sheet);
    assert_eq!(
        dir.bytes("stage.blk"),
        [
            1, 0, 0, 0, 0, 2, 0, 0, 0, 2, 5, 0, 0, 0, 0, 6, 0, 0, 0, 2, 3, 0, 0, 0, 0, 4, 0, 0, 0,
            2, 7, 0, 0, 0, 0, 8, 0, 0, 0, 2,
        ]
    );
    assert_eq!(
        dir.bytes("art.inc"),
        b"BLOCK_STAGE_0 = 0\nBLOCK_STAGE_1 = 1\nBLOCK_STAGE_COUNT = 2\nBLOCK_STAGE_WIDTH = 32\nBLOCK_STAGE_HEIGHT = 32\nBLOCK_STAGE_RECORDS_PER_BLOCK = 4\nBG_TILE_COUNT = 9\nSPRITE_TILE_COUNT = 0\n",
    );
    assert!(dir.report().contains(r#""width": 32, "height": 32, "record_width": 16, "record_height": 16, "count": 2, "records_per_block": 4"#));

    assert_code(
        dir.run(&["--blocks", "stage.png", "--block-size", "24x16"]),
        2,
        "must be a positive multiple of 16x16",
    );
    assert_code(
        dir.run(&["--blocks", "stage.png", "--block-size", "48x16"]),
        4,
        "must be a grid of 48x16 blocks",
    );
}

#[test]
fn native_decode_can_extract_pattern_banks_without_a_map() {
    let dir = Scratch::new("pattern-banks");
    let mut font = RgbaImage::from_pixel(8, 8, rgb(0x0f));
    font.put_pixel(1, 2, rgb(0x16));
    dir.save("font.png", &font);
    let mut sprite = RgbaImage::new(8, 8);
    sprite.put_pixel(3, 4, rgb(0x13));
    dir.save("sprite.png", &sprite);
    assert_code(
        dir.run(&["--font", "font.png:A", "--sprites", "sprite.png"]),
        0,
        "",
    );
    assert_code(dir.decode(&[]), 0, "");
    let background = dir.picture("decoded/background.png");
    let sprites = dir.picture("decoded/sprites.png");
    assert_eq!(background.dimensions(), (128, 128));
    assert_eq!(sprites.dimensions(), (128, 128));
    assert_eq!(
        image::imageops::crop_imm(&background, 8, 0, 8, 8).to_image(),
        font
    );
    assert_eq!(
        image::imageops::crop_imm(&sprites, 0, 0, 8, 8).to_image(),
        sprite
    );
}

#[test]
fn decode_refuses_invalid_native_files_before_installing_any_outputs() {
    let dir = Scratch::new("decode-errors");
    fs::create_dir(dir.0.join("out")).expect("make input directory");
    fs::write(dir.0.join("out/art.pal"), [0; 32]).expect("palette RAM");
    fs::write(dir.0.join("out/art.chr"), [0; 4096]).expect("truncated CHR");
    assert_code(dir.decode(&[]), 3, "out/art.chr: expected 8192 bytes");
    fs::write(dir.0.join("out/art.chr"), [0; 8192]).expect("CHR");
    fs::write(dir.0.join("out/screen.nam"), [0; 1024]).expect("nametable");
    fs::write(dir.0.join("out/stage.blk"), [0, 0, 0, 0, 4]).expect("invalid block");
    let args = ["--screen", "out/screen.nam", "--blocks", "out/stage.blk"];
    assert_code(dir.decode(&args), 3, "invalid block palette 4");
    fs::write(dir.0.join("out/stage.blk"), [0; 4]).expect("partial block");
    assert_code(
        dir.decode(&args),
        3,
        "expected complete five-byte block records",
    );
    assert!(!dir.0.join("decoded").exists());
}

#[test]
fn preview_uses_normal_overwrite_and_input_protection() {
    let dir = Scratch::new("preview-protection");
    let screen = RgbaImage::from_pixel(256, 240, rgb(0x0f));
    dir.save("screen.png", &screen);
    dir.save("preview.png", &RgbaImage::new(1, 1));
    assert_code(
        dir.run(&["--screen", "screen.png", "--preview", "preview.png"]),
        5,
        "already exists",
    );
    assert!(!dir.0.join("out/art.chr").exists());
    assert_code(
        dir.run(&[
            "--screen",
            "screen.png",
            "--preview",
            "screen.png",
            "--force",
        ]),
        5,
        "aliases an input",
    );
    assert_eq!(dir.picture("screen.png"), screen);
    assert_code(
        dir.run(&[
            "--screen",
            "screen.png",
            "--preview",
            "preview.png",
            "--force",
        ]),
        0,
        "",
    );
    assert_eq!(dir.picture("preview.png"), screen);
}

struct Watch(Child);

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn await_watch(predicate: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !predicate() {
        assert!(
            Instant::now() < deadline,
            "watch did not reach the expected state"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn watch_keeps_the_last_good_set_through_refusals_and_rebuilds_after_repair() {
    let dir = Scratch::new("watch");
    let mut screen = RgbaImage::from_pixel(256, 240, rgb(0x0f));
    dir.save("screen.png", &screen);
    let diagnostics = dir.0.join("watch.log");
    let log = fs::File::create(&diagnostics).expect("watch diagnostics file");
    let _watch = Watch(
        dir.encode_command(&[
            "--watch",
            "--preview",
            "preview.png",
            "--screen",
            "screen.png",
        ])
        .stdout(Stdio::null())
        .stderr(log)
        .spawn()
        .expect("start watch"),
    );
    let preview = dir.0.join("preview.png");
    await_watch(|| preview.exists());
    let snapshot = || {
        [
            "out/art.chr",
            "out/art.pal",
            "out/art.inc",
            "out/screen.nam",
            "out/report.json",
            "preview.png",
        ]
        .map(|name| fs::read(dir.0.join(name)).expect("converted file"))
    };
    let original = snapshot();
    fs::write(dir.0.join("screen.png"), b"partial save").expect("damage source");
    await_watch(|| {
        fs::read_to_string(&diagnostics).is_ok_and(|text| text.contains("cannot decode PNG"))
    });
    assert_eq!(snapshot(), original);
    screen.put_pixel(0, 0, rgb(0x16));
    dir.save("screen.png", &screen);
    await_watch(|| image::open(&preview).is_ok_and(|image| image.to_rgba8() == screen));
    let rebuilt = snapshot();
    assert_ne!(rebuilt[0], original[0]);
    assert_ne!(rebuilt[3], original[3]);
    assert_ne!(rebuilt[4], original[4]);
    assert_eq!(rebuilt[1], original[1]);
}

const SMS: &str = "sega-master-system";

fn sms_rgb(code: usize) -> Rgba<u8> {
    let c = common::palette_of(SMS)[code];
    Rgba([c.r, c.g, c.b, 255])
}

#[test]
fn master_system_screen_masks_blocks_and_sprites_round_trip() {
    let dir = Scratch::new("sms");
    fs::write(
        dir.0.join("sms.palettes"),
        "bg0 $10 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n\
         bg1 $39 0 $3F 3 0 0 0 0 0 0 0 0 0 0 0 0\n",
    )
    .expect("palettes");
    let mut stage = RgbaImage::from_pixel(256, 192, sms_rgb(0x39));
    stage.put_pixel(3, 2, sms_rgb(0x3f));
    dir.save("stage.png", &stage);
    let mut mask = RgbaImage::from_pixel(256, 192, Rgba([0, 0, 0, 255]));
    for y in 0..8 {
        for x in 8..16 {
            mask.put_pixel(x, y, Rgba([255; 4]));
        }
    }
    dir.save("mask.png", &mask);
    let mut ghost = RgbaImage::new(8, 16);
    ghost.put_pixel(4, 12, sms_rgb(0x3f));
    dir.save("ghost.png", &ghost);
    let mut heads = RgbaImage::from_pixel(16, 16, sms_rgb(3));
    heads.put_pixel(15, 15, sms_rgb(0x3f));
    dir.save("heads.png", &heads);

    let run = |args: &[&str]| {
        Command::new(BIN)
            .args(["tiles", "--machine", SMS, "--palettes", "sms.palettes"])
            .args(["-o", "out", "--name", "art"])
            .args(args)
            .current_dir(&dir.0)
            .output()
            .expect("run tiles")
    };
    assert_code(
        run(&["--front", "mask.png", "--screen", "stage.png"]),
        2,
        "--front must follow the --screen it marks",
    );
    for bad in ["mask.png", "sp0:mask.png", "bg0:"] {
        assert_code(
            run(&["--screen", "stage.png", "--recolour", bad]),
            2,
            "--recolour needs <palette>:<png>",
        );
    }
    let done = run(&[
        "--screen",
        "stage.png",
        "--front",
        "mask.png",
        "--recolour",
        "bg0:mask.png",
        "--blocks",
        "heads.png",
        "--block-size",
        "16x16",
        "--sprites",
        "ghost.png",
        "--sprite-size",
        "8x16",
        "--preview",
        "preview.png",
    ]);
    assert_code(done, 0, "");

    let map = dir.bytes("stage.nam");
    // The marked tile is in front, and shown in the first palette.
    assert_eq!(map[3], 0x10);
    let include = String::from_utf8(dir.bytes("art.inc")).expect("include");
    assert!(include.contains("SPRITE_GHOST_0 equ 4\n"), "{include}");
    assert!(include.contains("BLOCK_HEADS_COUNT equ 1\n"), "{include}");
    let preview = dir.picture("preview.png");
    assert_eq!(*preview.get_pixel(3, 2), sms_rgb(0x3f));
    assert_eq!(*preview.get_pixel(8, 0), sms_rgb(0x10));

    let decode = |args: &[&str], to: &str| {
        Command::new(BIN)
            .args(["tiles", "decode", "--machine", SMS, "--chr", "out/art.chr"])
            .args(["--palettes", "out/art.pal", "-o", to])
            .args(args)
            .current_dir(&dir.0)
            .output()
            .expect("decode tiles")
    };
    assert_code(decode(&["--blocks", "out/heads.blk"], "blocks"), 0, "");
    assert_eq!(dir.picture("blocks/heads.png"), heads);
    assert_code(decode(&[], "sheet"), 0, "");
    assert_eq!(dir.picture("sheet/tiles.png").width(), 128);
}
