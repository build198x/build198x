//! `build198x image --format planar` and `--size native`.
//!
//! The raw planes and the ILBM writer are two routes to one answer, so the
//! tests check that they agree: the planes file must equal what
//! `decode_planar` reads from the same conversion written as ILBM, and the
//! palette file must equal the ILBM CMAP at four bits per gun.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use build198x::format::ilbm;

const BIN: &str = env!("CARGO_BIN_EXE_build198x");
const AMIGA: &str = "commodore-amiga-ocs";

/// A fresh directory for one test's outputs.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "build198x-image-planar-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

/// Write a PNG whose pixel at (x, y) is `colours[pick(x, y)]`.
fn png(path: &Path, width: u32, height: u32, colours: &[[u8; 3]], pick: fn(u32, u32) -> usize) {
    let img = image::RgbImage::from_fn(width, height, |x, y| {
        image::Rgb(colours[pick(x, y) % colours.len()])
    });
    img.save(path).expect("write fixture PNG");
}

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .arg("image")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("run CLI")
}

fn read(dir: &Path, name: &str) -> Vec<u8> {
    std::fs::read(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// Black, white, red and blue: four colours, so two planes.
const FOUR: [[u8; 3]; 4] = [[0, 0, 0], [255, 255, 255], [255, 0, 0], [0, 0, 255]];

fn checker(x: u32, y: u32) -> usize {
    ((x / 3) + (y / 2) * 3) as usize
}

/// Convert `input` both ways with the same flags; return the ILBM's planar
/// decode alongside the raw planes and palette files.
fn both_ways(dir: &Path, input: &str, extra: &[&str]) -> (ilbm::Planar, Vec<u8>, Vec<u8>) {
    let mut planar_args = vec![
        input,
        "--machine",
        AMIGA,
        "--format",
        "planar",
        "-o",
        "out.bin",
        "--dither",
        "none",
    ];
    planar_args.extend_from_slice(extra);
    let out = run(dir, &planar_args);
    assert!(
        out.status.success(),
        "planar: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let ilbm_extra: Vec<&str> = extra
        .iter()
        .copied()
        .filter(|a| !a.starts_with("--layout") && *a != "interleaved" && *a != "planes")
        .collect();
    let mut ilbm_args = vec![
        input,
        "--machine",
        AMIGA,
        "--format",
        "ilbm",
        "-o",
        "out.iff",
        "--dither",
        "none",
    ];
    ilbm_args.extend_from_slice(&ilbm_extra);
    let out = run(dir, &ilbm_args);
    assert!(
        out.status.success(),
        "ilbm: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let decoded = ilbm::decode_planar(&read(dir, "out.iff")).expect("decode ILBM");
    (decoded, read(dir, "out.bin"), read(dir, "out.pal.bin"))
}

fn planes_in_turn(decoded: &ilbm::Planar) -> Vec<u8> {
    (0..decoded.n_planes())
        .flat_map(|p| decoded.plane(p).expect("plane").to_vec())
        .collect()
}

fn palette_words(decoded: &ilbm::Planar) -> Vec<u8> {
    (0..1usize << decoded.n_planes())
        .flat_map(|i| {
            let word = decoded.palette().get(i).map_or(0u16, |&[r, g, b]| {
                (u16::from(r >> 4) << 8) | (u16::from(g >> 4) << 4) | u16::from(b >> 4)
            });
            word.to_be_bytes()
        })
        .collect()
}

#[test]
fn planes_match_the_ilbm_writer_at_screen_size() {
    let dir = scratch("screen");
    png(&dir.join("art.png"), 64, 16, &FOUR, checker);
    let (decoded, planes, palette) = both_ways(&dir, "art.png", &[]);

    assert_eq!(
        (decoded.width(), decoded.height()),
        (320, 256),
        "fitted to the screen"
    );
    assert_eq!(decoded.n_planes(), 2);
    assert_eq!(planes, planes_in_turn(&decoded));
    assert_eq!(palette, palette_words(&decoded));
}

#[test]
fn native_size_keeps_the_art_pixel_for_pixel() {
    let dir = scratch("native");
    // 304 pixels is 19 words: 38 bytes a row with no padding.
    png(&dir.join("strip.png"), 304, 8, &FOUR, checker);
    let (decoded, planes, palette) = both_ways(&dir, "strip.png", &["--size", "native"]);

    assert_eq!((decoded.width(), decoded.height()), (304, 8));
    assert_eq!(planes.len(), 38 * 8 * 2);
    assert_eq!(planes, planes_in_turn(&decoded));
    assert_eq!(palette, palette_words(&decoded));

    // Pixel (0, 0) is FOUR[0], black, which sorts first: index 0, so the
    // leftmost bit of both planes' first byte is clear. Pixel (3, 0) is
    // FOUR[1], white, which sorts last of the four: index 3, both bits set.
    let plane_len = 38 * 8;
    for plane in [&planes[..plane_len], &planes[plane_len..]] {
        assert_eq!(plane[0] & 0x80, 0, "pixel 0 is colour 0");
        assert_eq!(plane[0] & 0x10, 0x10, "pixel 3 is colour 3");
    }
}

#[test]
fn native_rows_pad_to_a_word_with_colour_zero() {
    let dir = scratch("pad");
    // 20 pixels need two words: 4 bytes a row, the last 12 bits padding.
    // Pixel 0 is black (colour 0) and the rest white (colour 1).
    png(
        &dir.join("narrow.png"),
        20,
        4,
        &[[0, 0, 0], [255, 255, 255]],
        |x, _| usize::from(x != 0),
    );
    let out = run(
        &dir,
        &[
            "narrow.png",
            "--machine",
            AMIGA,
            "--format",
            "planar",
            "--size",
            "native",
            "-o",
            "narrow.bin",
            "--dither",
            "none",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let planes = read(&dir, "narrow.bin");
    assert_eq!(planes.len(), 4 * 4, "one plane, 4 rows of 4 bytes");
    for row in planes.chunks(4) {
        assert_eq!(row, [0x7f, 0xff, 0xf0, 0x00]);
    }
}

#[test]
fn interleaved_holds_the_same_rows_in_row_order() {
    let dir = scratch("interleaved");
    png(&dir.join("strip.png"), 304, 8, &FOUR, checker);
    let (decoded, planes, _) = both_ways(
        &dir,
        "strip.png",
        &["--size", "native", "--layout", "interleaved"],
    );

    let row = decoded.row_bytes();
    let mut expected = Vec::new();
    for y in 0..usize::from(decoded.height()) {
        for p in 0..decoded.n_planes() {
            expected.extend_from_slice(&decoded.plane(p).expect("plane")[y * row..(y + 1) * row]);
        }
    }
    assert_eq!(planes, expected);
}

#[test]
fn palette_pads_to_every_register_the_planes_can_reach() {
    let dir = scratch("palette");
    // Three colours need two planes, so four registers; the fourth is $0000.
    png(&dir.join("three.png"), 30, 6, &FOUR[..3], checker);
    let (decoded, _, palette) = both_ways(&dir, "three.png", &["--size", "native"]);
    assert_eq!(decoded.n_planes(), 2);
    assert_eq!(palette.len(), 4 * 2);
    assert_eq!(&palette[6..], &[0, 0]);
    // Sorted by red, green, blue: black, red ($0F00), white ($0FFF).
    assert_eq!(&palette[..6], &[0x00, 0x00, 0x0f, 0x00, 0x0f, 0xff]);
}

#[test]
fn layout_and_size_are_refused_where_they_do_not_apply() {
    let dir = scratch("usage");
    png(&dir.join("art.png"), 32, 32, &FOUR, checker);

    let cases: [&[&str]; 4] = [
        &["--machine", AMIGA, "--format", "ilbm", "--layout", "planes"],
        &[
            "--machine",
            AMIGA,
            "--format",
            "planar",
            "--layout",
            "sideways",
        ],
        &["--machine", AMIGA, "--format", "planar", "--size", "huge"],
        &[
            "--machine",
            "sinclair-zx-spectrum",
            "--format",
            "scr",
            "--size",
            "native",
        ],
    ];
    for flags in cases {
        let mut args = vec!["art.png"];
        args.extend_from_slice(flags);
        let out = run(&dir, &args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "{flags:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn an_existing_palette_file_needs_force() {
    let dir = scratch("clobber");
    png(&dir.join("art.png"), 32, 32, &FOUR, checker);
    std::fs::write(dir.join("art.pal.bin"), b"keep").expect("seed palette");

    let args = [
        "art.png",
        "--machine",
        AMIGA,
        "--format",
        "planar",
        "--size",
        "native",
        "--dither",
        "none",
        "-o",
        "art.bin",
    ];
    let out = run(&dir, &args);
    assert_eq!(
        out.status.code(),
        Some(5),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!dir.join("art.bin").exists(), "nothing written");
    assert_eq!(read(&dir, "art.pal.bin"), b"keep");

    let mut forced = args.to_vec();
    forced.push("--force");
    let out = run(&dir, &forced);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(read(&dir, "art.pal.bin").len(), 4 * 2);
}

#[test]
fn the_report_echoes_size_and_layout() {
    let dir = scratch("report");
    png(&dir.join("art.png"), 32, 8, &FOUR, checker);
    let out = run(
        &dir,
        &[
            "art.png",
            "--machine",
            AMIGA,
            "--format",
            "planar",
            "--size",
            "native",
            "--layout",
            "interleaved",
            "-o",
            "art.bin",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report = String::from_utf8(out.stdout).expect("UTF-8 report");
    assert!(report.contains("\"size\": \"native\""), "{report}");
    assert!(report.contains("\"layout\": \"interleaved\""), "{report}");
    assert!(
        report.contains("\"art.pal.bin\""),
        "palette listed in outputs: {report}"
    );
}

/// Write an indexed PNG (colour type 3, 8 bits an index) with `palette` in
/// the order given. The `image` crate writes no indexed PNGs, so this
/// stores the pixels in uncompressed deflate blocks.
fn indexed_png(
    path: &Path,
    width: u32,
    height: u32,
    palette: &[[u8; 3]],
    pick: fn(u32, u32) -> u8,
) {
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &b in bytes {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&u32::try_from(data.len()).expect("chunk fits").to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    let mut raw = Vec::new();
    for y in 0..height {
        raw.push(0); // no filter
        raw.extend((0..width).map(|x| pick(x, y)));
    }
    let mut zlib = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, block) in blocks.iter().enumerate() {
        zlib.push(u8::from(i + 1 == blocks.len()));
        let len = u16::try_from(block.len()).expect("block fits");
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 3, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"PLTE", &palette.concat());
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);
    std::fs::write(path, png).expect("write indexed PNG");
}

/// Out of red, green, blue order, with index 2 unused.
const KEPT: [[u8; 3]; 5] = [
    [0xff, 0xff, 0xff],
    [0x00, 0x00, 0x00],
    [0xff, 0x00, 0x00],
    [0x00, 0x00, 0xff],
    [0x00, 0xff, 0x00],
];

fn kept_pick(x: u32, y: u32) -> u8 {
    [0, 1, 3, 4][((x + y) % 4) as usize]
}

fn kept_args<'a>(extra: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec![
        "art.png",
        "--machine",
        AMIGA,
        "--format",
        "planar",
        "--size",
        "native",
        "--keep-palette",
        "-o",
        "art.bin",
    ];
    args.extend_from_slice(extra);
    args
}

#[test]
fn keep_palette_keeps_the_png_order_and_every_index() {
    let dir = scratch("kept");
    indexed_png(&dir.join("art.png"), 16, 2, &KEPT, kept_pick);
    let out = run(&dir, &kept_args(&[]));
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // Five entries need three planes, so eight registers: the PNG's order,
    // the unused entry included, then black.
    let words: Vec<u8> = KEPT
        .iter()
        .map(|&[r, g, b]| (u16::from(r >> 4) << 8) | (u16::from(g >> 4) << 4) | u16::from(b >> 4))
        .chain([0, 0, 0])
        .flat_map(u16::to_be_bytes)
        .collect();
    assert_eq!(read(&dir, "art.pal.bin"), words);

    // Each plane in turn, one 16-pixel word a row, MSB leftmost.
    let mut planes = Vec::new();
    for plane in 0..3 {
        for y in 0..2 {
            let word = (0..16).fold(0u16, |w, x| {
                (w << 1) | u16::from((kept_pick(x, y) >> plane) & 1)
            });
            planes.extend_from_slice(&word.to_be_bytes());
        }
    }
    assert_eq!(read(&dir, "art.bin"), planes);

    let report = String::from_utf8(out.stdout).expect("UTF-8 report");
    assert!(report.contains("\"kind\": \"kept\""), "{report}");
    assert!(report.contains("\"keep_palette\": true"), "{report}");
    assert!(report.contains("\"dither\": \"none\""), "{report}");
    assert!(!report.contains("already constrained"), "{report}");
}

#[test]
fn keep_palette_is_refused_without_native_size_or_with_dither() {
    let dir = scratch("kept-usage");
    indexed_png(&dir.join("art.png"), 16, 2, &KEPT, kept_pick);
    let cases: [&[&str]; 3] = [
        &[
            "art.png",
            "--machine",
            AMIGA,
            "--format",
            "planar",
            "--keep-palette",
        ],
        &kept_args(&["--dither", "fs"]),
        &kept_args(&["--dither-strength", "8"]),
    ];
    for args in cases {
        let out = run(&dir, args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn keep_palette_needs_an_indexed_png() {
    let dir = scratch("kept-truecolour");
    png(&dir.join("art.png"), 16, 2, &FOUR, checker);
    let out = run(&dir, &kept_args(&[]));
    assert_eq!(out.status.code(), Some(3));
    let report = String::from_utf8(out.stdout).expect("UTF-8 report");
    assert!(report.contains("indexed PNG"), "{report}");
}

#[test]
fn keep_palette_refuses_colours_the_machine_cannot_show_or_tell_apart() {
    let dir = scratch("kept-bad");
    let mut off_gamut = KEPT;
    off_gamut[2] = [0x12, 0x34, 0x56];
    let mut twice = KEPT;
    twice[2] = KEPT[0];
    for (palette, says) in [(off_gamut, "entry 2, #123456"), (twice, "entries 0 and 2")] {
        indexed_png(&dir.join("art.png"), 16, 2, &palette, kept_pick);
        let out = run(&dir, &kept_args(&["--force"]));
        assert_eq!(out.status.code(), Some(4));
        let report = String::from_utf8(out.stdout).expect("UTF-8 report");
        assert!(report.contains(says), "{says}: {report}");
    }
}
