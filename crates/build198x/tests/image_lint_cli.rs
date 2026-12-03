//! `build198x image lint` on the shared Spectrum fixtures.
//!
//! Each fixture is drawn here, from a recipe, and committed under
//! `tests/fixtures/image-lint/sinclair-zx-spectrum/` with `cases.json`, which
//! lists the rules each case must break. Code198x's sprite course tests
//! @build198x/web against the same files, so the CLI and the browser must
//! agree on every case. Run with `UPDATE_GOLDEN=1` to rewrite the fixtures
//! after a deliberate, reviewed change to a recipe.

mod common;

use std::path::PathBuf;
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_build198x");
const ZX: &str = "sinclair-zx-spectrum";

const BLACK: usize = 0;
const BLUE: usize = 1;
const RED: usize = 2;
const MAGENTA: usize = 3;
const GREEN: usize = 4;
const YELLOW: usize = 6;
const WHITE: usize = 7;
const BRIGHT_RED: usize = 10;
const BRIGHT_CYAN: usize = 13;

/// A 16 × 16 jar, two cells by two: `#` is the shape, `.` the paper.
const JAR: [&str; 16] = [
    "................",
    ".....######.....",
    ".....#....#.....",
    "....########....",
    "...#........#...",
    "..#..........#..",
    "..#..######..#..",
    "..#.#......#.#..",
    "..#.#......#.#..",
    "..#..######..#..",
    "..#..........#..",
    "..#..........#..",
    "...#........#...",
    "....########....",
    "................",
    "................",
];

/// A 16 × 16 ball, for the second correct answer.
const BALL: [&str; 16] = [
    "................",
    "................",
    "......####......",
    "....########....",
    "...##########...",
    "...##########...",
    "..############..",
    "..############..",
    "..############..",
    "..############..",
    "...##########...",
    "...##########...",
    "....########....",
    "......####......",
    "................",
    "................",
];

struct Image {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Image {
    /// Draws `shape`, with `ink(column, row)` choosing each cell's ink.
    fn draw(shape: &[&str], paper: usize, ink: impl Fn(u32, u32) -> usize) -> Self {
        let pal = common::palette_of(ZX);
        let height = u32::try_from(shape.len()).expect("fits");
        let width = u32::try_from(shape[0].len()).expect("fits");
        let mut rgba = Vec::new();
        for (y, row) in (0u32..).zip(shape) {
            for (x, ch) in (0u32..).zip(row.chars()) {
                let c = pal[if ch == '#' { ink(x / 8, y / 8) } else { paper }];
                rgba.extend([c.r, c.g, c.b, 255]);
            }
        }
        Self {
            width,
            height,
            rgba,
        }
    }

    /// Black under the shape and `grow` pixels around it, white elsewhere.
    fn mask(shape: &[&str], grow: i32) -> Self {
        let near = |x: i32, y: i32| {
            (-grow..=grow).any(|dy| {
                (-grow..=grow).any(|dx| {
                    let (sx, sy) = (x + dx, y + dy);
                    sy >= 0
                        && sx >= 0
                        && shape
                            .get(sy as usize)
                            .and_then(|r| r.as_bytes().get(sx as usize))
                            == Some(&b'#')
                })
            })
        };
        let rows: Vec<String> = (0..shape.len())
            .map(|y| {
                (0..shape[0].len())
                    .map(|x| if near(x as i32, y as i32) { '#' } else { '.' })
                    .collect()
            })
            .collect();
        let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
        Self::draw(&rows, WHITE, |_, _| BLACK)
    }

    fn set(&mut self, x: u32, y: u32, rgba: [u8; 4]) {
        let at = ((y * self.width + x) * 4) as usize;
        self.rgba[at..at + 4].copy_from_slice(&rgba);
    }

    fn colour(index: usize) -> [u8; 4] {
        let c = common::palette_of(ZX)[index];
        [c.r, c.g, c.b, 255]
    }

    /// Recolours the pixels of cell (column, row) that are `from`.
    fn recolour_cell(&mut self, column: u32, row: u32, from: usize, to: [u8; 4]) {
        for y in row * 8..row * 8 + 8 {
            for x in column * 8..column * 8 + 8 {
                let at = ((y * self.width + x) * 4) as usize;
                if self.rgba[at..at + 4] == Self::colour(from) {
                    self.set(x, y, to);
                }
            }
        }
    }

    fn crop_width(&self, width: u32) -> Self {
        let mut rgba = Vec::new();
        for y in 0..self.height {
            let row = (y * self.width * 4) as usize;
            rgba.extend_from_slice(&self.rgba[row..row + (width * 4) as usize]);
        }
        Self {
            width,
            height: self.height,
            rgba,
        }
    }
}

fn reference() -> Image {
    Image::draw(&JAR, BLACK, |_, _| BRIGHT_CYAN)
}

/// Every fixture: its file name and recipe.
fn recipes() -> Vec<(&'static str, Image)> {
    let mut clash = reference();
    clash.set(7, 3, Image::colour(BRIGHT_RED));
    let mut bright = reference();
    bright.recolour_cell(0, 1, BLACK, Image::colour(BLUE));
    let mut see_through = reference();
    see_through.recolour_cell(0, 0, BLACK, [0, 0, 0, 0]);
    let mut off_palette = reference();
    off_palette.set(6, 1, [0x00, 0xc8, 0xc8, 255]);
    let mut gap = Image::mask(&JAR, 0);
    for x in 5..8 {
        gap.set(x, 1, Image::colour(WHITE));
    }
    let mut grey = Image::mask(&JAR, 0);
    grey.set(0, 15, [0x80, 0x80, 0x80, 255]);
    vec![
        ("reference.png", reference()),
        ("reference-mask.png", Image::mask(&JAR, 0)),
        (
            "alternative.png",
            Image::draw(&BALL, BLACK, |column, row| {
                [[RED, YELLOW], [GREEN, MAGENTA]][row as usize][column as usize]
            }),
        ),
        ("alternative-mask.png", Image::mask(&BALL, 1)),
        ("wrong-clash.png", clash),
        ("wrong-bright.png", bright),
        ("wrong-see-through.png", see_through),
        ("wrong-off-palette.png", off_palette),
        ("wrong-size.png", reference().crop_width(12)),
        ("wrong-mask-gap.png", gap),
        ("wrong-mask-colours.png", grey),
    ]
}

/// Each case: the image, its mask if any, and the rules it must break.
const CASES: &[(&str, Option<&str>, &[&str])] = &[
    ("reference.png", Some("reference-mask.png"), &[]),
    ("alternative.png", Some("alternative-mask.png"), &[]),
    (
        "wrong-clash.png",
        Some("reference-mask.png"),
        &["cell-colours"],
    ),
    ("wrong-bright.png", None, &["cell-colours"]),
    ("wrong-see-through.png", None, &["see-through"]),
    (
        "wrong-off-palette.png",
        Some("reference-mask.png"),
        &["off-palette"],
    ),
    ("wrong-size.png", None, &["size"]),
    ("reference.png", Some("wrong-mask-gap.png"), &["mask-gap"]),
    (
        "reference.png",
        Some("wrong-mask-colours.png"),
        &["mask-colours"],
    ),
];

fn dir() -> PathBuf {
    common::fixtures().join("image-lint").join(ZX)
}

fn cases_json() -> String {
    let cases: Vec<String> = CASES
        .iter()
        .map(|(image, mask, rules)| {
            let mask = mask.map_or_else(|| "null".to_owned(), |m| format!("\"{m}\""));
            let rules: Vec<String> = rules.iter().map(|r| format!("\"{r}\"")).collect();
            format!(
                "  {{\"image\": \"{image}\", \"mask\": {mask}, \"rules\": [{}]}}",
                rules.join(", ")
            )
        })
        .collect();
    format!(
        "{{\n\"machine\": \"{ZX}\",\n\"cases\": [\n{}\n]\n}}\n",
        cases.join(",\n")
    )
}

#[test]
fn the_fixtures_match_their_recipes() {
    let dir = dir();
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(&dir).expect("create fixture dir");
        for (name, image) in recipes() {
            image::RgbaImage::from_raw(image.width, image.height, image.rgba)
                .expect("buffer fits")
                .save(dir.join(name))
                .expect("write fixture");
        }
        std::fs::write(dir.join("cases.json"), cases_json()).expect("write cases");
        return;
    }
    for (name, image) in recipes() {
        let committed = image::open(dir.join(name))
            .unwrap_or_else(|e| panic!("{name}: {e}; run with UPDATE_GOLDEN=1 to create it"))
            .to_rgba8();
        assert_eq!(
            (committed.width(), committed.height()),
            (image.width, image.height),
            "{name}"
        );
        assert!(
            committed.into_raw() == image.rgba,
            "{name} differs from its recipe"
        );
    }
    let committed = std::fs::read_to_string(dir.join("cases.json")).expect("cases.json");
    assert_eq!(committed, cases_json());
}

fn lint(args: &[&str]) -> Output {
    Command::new(BIN)
        .args(["image", "lint", "--machine", ZX])
        .args(args)
        .current_dir(dir())
        .output()
        .expect("run CLI")
}

/// The rule of each finding the text output lists.
fn rules_of(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.split(": ").nth(1).map(str::to_owned))
        .collect()
}

#[test]
fn every_case_breaks_exactly_its_rules() {
    for (image, mask, expected) in CASES {
        let mut args = vec![*image];
        if let Some(mask) = mask {
            args.extend(["--mask", mask]);
        }
        let out = lint(&args);
        let mut found = rules_of(&out);
        found.dedup();
        assert_eq!(
            found,
            *expected,
            "{image} with {mask:?}: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        let code = if expected.is_empty() { 0 } else { 1 };
        assert_eq!(out.status.code(), Some(code), "{image} with {mask:?}");
    }
}

#[test]
fn text_names_the_cell_and_json_carries_the_data() {
    let out = lint(&["wrong-clash.png"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.starts_with("wrong-clash.png:cell 0,0: cell-colours: colours 0, 10, 13"),
        "{text}"
    );

    let out = lint(&["wrong-off-palette.png", "--format", "json"]);
    let json = String::from_utf8_lossy(&out.stdout);
    assert!(
        json.contains(r##""rule":"off-palette","cell":{"column":0,"row":0},"colour":"#00c8c8","pixels":1,"nearest":5"##),
        "{json}"
    );
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn size_can_be_required() {
    assert_eq!(
        lint(&["reference.png", "--size", "16x16"]).status.code(),
        Some(0)
    );
    let out = lint(&["reference.png", "--size", "16x24"]);
    assert_eq!(rules_of(&out), ["size"]);
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn the_paper_decides_which_pixels_need_the_mask() {
    // On cyan paper the black pixels become the shape, and the mask is white
    // under most of them.
    let out = lint(&[
        "reference.png",
        "--mask",
        "reference-mask.png",
        "--paper",
        "13",
    ]);
    assert_eq!(rules_of(&out).first().map(String::as_str), Some("mask-gap"));
}

#[test]
fn bad_arguments_and_unreadable_images_have_their_own_codes() {
    assert_eq!(
        lint(&["missing.png"]).status.code(),
        Some(3),
        "missing image"
    );
    assert_eq!(lint(&["cases.json"]).status.code(), Some(3), "not an image");
    assert_eq!(lint(&[]).status.code(), Some(2), "no image");
    assert_eq!(
        lint(&["reference.png", "--size", "16"]).status.code(),
        Some(2),
        "bad size"
    );
    assert_eq!(
        lint(&["reference.png", "--paper", "99"]).status.code(),
        Some(2),
        "paper off the palette"
    );
    let two = lint(&[
        "reference.png",
        "alternative.png",
        "--mask",
        "reference-mask.png",
    ]);
    assert_eq!(two.status.code(), Some(2), "one mask, two images");
    let c64 = Command::new(BIN)
        .args([
            "image",
            "lint",
            "--machine",
            "commodore-c64",
            "reference.png",
        ])
        .current_dir(dir())
        .output()
        .expect("run CLI");
    assert_eq!(c64.status.code(), Some(2), "unsupported machine");
}

#[test]
fn help_describes_every_rule() {
    let out = Command::new(BIN)
        .args(["image", "lint", "--help"])
        .output()
        .expect("run CLI");
    let help = String::from_utf8_lossy(&out.stdout);
    for rule in [
        "size",
        "mask-size",
        "see-through",
        "off-palette",
        "cell-colours",
        "mask-colours",
        "mask-gap",
    ] {
        assert!(
            help.contains(&format!("  {rule} ")),
            "{rule} missing from: {help}"
        );
    }
}
