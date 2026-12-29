//! The `build198x` CLI — the agent-native front-end over the image
//! conversion pipeline: `build198x image <inputs...> --machine <id>
//! --format <f> [options]` drives [`build198x::convert::pipeline`] and the
//! [`build198x::format`] codecs, and emits a machine-readable JSON report
//! (stdout by default, `--report <path>` for a file).
//!
//! Dependency stance follows the Asm198x CLI precedent exactly: hand-rolled
//! argument parsing and a hand-rolled JSON emitter — no clap, no serde
//! (Asm198x uses neither, and the report surface here is a small flat
//! object with known keys, so fixed key order falls out for free).
//!
//! # Exit codes
//!
//! Every command shares one table ([`exit`], printed by `build198x --help`):
//!
//! | code | meaning |
//! |------|---------|
//! | 0 | success |
//! | 1 | check failed: `adf verify` found damage, `basic lint` found listings unlike LIST, or `image lint` found an image the machine can't show |
//! | 2 | usage or argument error |
//! | 3 | input missing, unreadable or the wrong format |
//! | 4 | valid input, but the output can't be built from it |
//! | 5 | output exists (without `--force`) or can't be written |
//! | 6 | partial batch: some inputs succeeded, some failed |
//!
//! For `image`, single-input runs use the specific code. A batch where every input
//! failed uses 3 when every failure was a decode failure, otherwise 5 if
//! any failure was IO, otherwise 4; a mixed batch uses 6.
//!
//! # Behaviour notes
//!
//! - Outputs are written **atomically**: bytes go to a temp file in the
//!   destination directory, then rename — a failed run never leaves a
//!   truncated output.
//! - Existing outputs are **never overwritten without `--force`**, and the
//!   check happens before any conversion work.
//! - Animated GIFs convert their **first frame** (the `image` crate's
//!   default frame for non-animated decode) with a warning in the report.
//!
//! # JSON report schema
//!
//! Top-level keys are **always present**, in fixed order:
//! `converter_version`, `mediaspec_version`, `machine`, `mode`, `format`,
//! `palette`, `options`, `files`, `summary`.
//!
//! - `palette` reflects the **first successful conversion**: named palettes
//!   echo its interpretation name and colours (falling back to the spec's
//!   pinned default when every input failed); generated (gamut) palettes
//!   echo the first successful conversion's colours, empty when none
//!   succeeded.
//!
//! Per entry in `files`:
//!
//! - **Always present**: `input`, `status` (`"ok"`/`"error"`), `outputs`
//!   (paths actually written, possibly empty), `warnings` (always present
//!   but may be empty).
//! - **Conditional**: `error` (`kind` + `message`) appears only on failure
//!   — absent on success; `quality` (`mean_error`,
//!   `cells_over_threshold`) appears only once conversion ran — absent
//!   when the entry failed before the pipeline stage (no-clobber check,
//!   read, or decode).
//!
//! For the Amiga formats `options` also carries `size`
//! (`"screen"`/`"native"`), and for `--format planar` `layout`
//! (`"planes"`/`"interleaved"`). Spectrum and C64 reports carry neither.
//!
//! # Amiga raw planes
//!
//! `--format planar` writes two memory images for `INCBIN`: the output
//! path holds the bitplanes, and `<stem>.pal.bin` beside it holds one
//! big-endian `$0RGB` word per colour register from COLOR00, padded with
//! `$0000` to `2^planes` entries. Each plane row is word-aligned, MSB =
//! leftmost pixel. The palette is sorted by red, green, blue, so black
//! is colour 0 whenever the art uses it; `--keep-palette` instead takes an
//! indexed PNG's own palette, in its order, and each pixel keeps its index,
//! so a program can rely on which register holds which colour (the palette
//! section's `kind` is then `kept`). `--layout planes` stores each
//! whole plane in turn;
//! `--layout interleaved` stores one row of every plane in turn. See
//! `decisions/demand-gate-amiga-planar.md`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};

use build198x::amiga_title;
use build198x::convert::colour::Metric;
use build198x::convert::dither::DitherMode;
use build198x::convert::normalise;
use build198x::convert::pipeline::{Conversion, Options, Size, convert};
use build198x::format::{art_studio, ilbm, koala, scr};
use format198x_commodore_amiga_adf as adf;
use mediaspec198x::{ConstraintRule, PaletteModel, Rgb};

mod amsdos_cli;
mod crt_cli;
mod d64_cli;
mod dfs_cli;
mod gemdos_cli;
mod hdf_cli;
mod msxdos_cli;
mod tiles_cli;

/// Monotonic counter making temp-file names unique within the process.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Exit codes, one per kind of failure and shared by every command, so a
/// script can act on the code alone. `build198x-adf` prints the same table;
/// a test holds the two equal.
mod exit {
    /// A check ran and said no: `adf verify` found damage, `basic lint`
    /// found listings unlike what LIST shows, or `image lint` found an image
    /// the machine can't show.
    pub const CHECK_FAILED: u8 = 1;
    /// A usage or argument error.
    pub const USAGE: u8 = 2;
    /// An input is missing, unreadable or the wrong format.
    pub const INPUT: u8 = 3;
    /// The inputs are valid, but the output can't be built from them.
    pub const BUILD: u8 = 4;
    /// The output exists (without `--force`) or can't be written.
    pub const OUTPUT: u8 = 5;
    /// Some inputs of a batch succeeded and some failed.
    pub const PARTIAL: u8 = 6;

    /// What each command's own help says, so none repeats the table.
    pub const POINTER: &str = "exit codes: the same for every command; see `build198x --help`";

    /// The table every `--help` points at.
    pub const TABLE: &str = "exit codes (the same for every command):\n\
        \x20 0  success\n\
        \x20 1  check failed: verify found damage, or a lint found problems\n\
        \x20 2  usage or argument error\n\
        \x20 3  input missing, unreadable or the wrong format\n\
        \x20 4  valid input, but the output can't be built from it (e.g. it doesn't fit)\n\
        \x20 5  output exists (without --force) or can't be written\n\
        \x20 6  partial batch: some inputs succeeded, some failed";
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.split_first() {
        None => {
            eprintln!("{}", top_usage());
            ExitCode::from(exit::USAGE)
        }
        Some((cmd, rest)) => match cmd.as_str() {
            "image" => image_command(rest),
            "tiles" => tiles_cli::command(rest),
            "beeper" => beeper_command(rest),
            "adf" => adf_command(rest),
            "amsdos" => amsdos_cli::command(rest),
            "gemdos" => gemdos_cli::command(rest),
            "msxdos" => msxdos_cli::command(rest),
            "crt" => crt_cli::command(rest),
            "d64" => d64_cli::command(rest),
            "dfs" => dfs_cli::command(rest),
            "hdf" => hdf_cli::command(rest),
            "basic" => basic_command(rest),
            "plus3" => plus3_command(rest),
            "tape" => tape_command(rest),
            "--version" | "-V" => {
                println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
                ExitCode::SUCCESS
            }
            "--help" | "-h" | "help" => {
                println!("{}", top_usage());
                ExitCode::SUCCESS
            }
            other => {
                eprintln!("build198x: unknown command `{other}`\n\n{}", top_usage());
                ExitCode::from(exit::USAGE)
            }
        },
    }
}

/// The output format requested with `--format`. Each format pins one
/// machine, and all but ILBM pin one screen mode.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    /// Spectrum screen dump (`sinclair-zx-spectrum`, mode `standard`).
    Scr,
    /// C64 Koala Painter (`commodore-c64`, mode `multicolour-bitmap`).
    Koala,
    /// C64 OCP Art Studio (`commodore-c64`, mode `hires-bitmap`).
    ArtStudio,
    /// Amiga IFF/ILBM (`commodore-amiga-ocs`, mode from `--mode`).
    Ilbm,
    /// Amiga raw bitplanes plus a palette file (`commodore-amiga-ocs`,
    /// mode from `--mode`).
    Planar,
}

impl Format {
    fn parse(token: &str) -> Option<Self> {
        match token {
            "scr" => Some(Self::Scr),
            "koala" => Some(Self::Koala),
            "art-studio" => Some(Self::ArtStudio),
            "ilbm" => Some(Self::Ilbm),
            "planar" => Some(Self::Planar),
            _ => None,
        }
    }

    fn token(self) -> &'static str {
        match self {
            Self::Scr => "scr",
            Self::Koala => "koala",
            Self::ArtStudio => "art-studio",
            Self::Ilbm => "ilbm",
            Self::Planar => "planar",
        }
    }

    /// The machine id this format belongs to.
    fn machine_id(self) -> &'static str {
        match self {
            Self::Scr => "sinclair-zx-spectrum",
            Self::Koala | Self::ArtStudio => "commodore-c64",
            Self::Ilbm | Self::Planar => "commodore-amiga-ocs",
        }
    }

    /// The screen mode this format implies (`None` for the Amiga formats,
    /// which take `--mode`).
    fn implied_mode(self) -> Option<&'static str> {
        match self {
            Self::Scr => Some("standard"),
            Self::Koala => Some("multicolour-bitmap"),
            Self::ArtStudio => Some("hires-bitmap"),
            Self::Ilbm | Self::Planar => None,
        }
    }

    /// Default output file extension.
    fn extension(self) -> &'static str {
        match self {
            Self::Scr => "scr",
            Self::Koala => "koa",
            Self::ArtStudio => "art",
            Self::Ilbm => "iff",
            Self::Planar => "bin",
        }
    }
}

/// How `--format planar` orders the bitplanes in its output.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    /// Each whole plane in turn: plane 0, then plane 1, ...
    Planes,
    /// One row of every plane in turn: row 0 of plane 0, row 0 of plane 1, ...
    Interleaved,
}

impl Layout {
    fn token(self) -> &'static str {
        match self {
            Self::Planes => "planes",
            Self::Interleaved => "interleaved",
        }
    }
}

/// The CLI token for a size choice (the report's `options.size` echoes it).
fn size_token(size: Size) -> &'static str {
    match size {
        Size::Screen => "screen",
        Size::Native => "native",
    }
}

/// Fully validated `image` subcommand arguments.
struct ImageArgs {
    inputs: Vec<String>,
    machine: String,
    format: Format,
    mode: String,
    /// Palette interpretation name (fixed-palette machines only).
    palette: Option<String>,
    metric: Metric,
    dither: DitherMode,
    /// Dither strength 0..=64; 0 is the canonical no-dither state
    /// (`--dither none` sets it, and `--dither-strength 0` means the same).
    strength: u8,
    matte: [u8; 3],
    exhaustive_background: bool,
    /// Fit to the screen or keep the art's own size (Amiga formats only).
    size: Size,
    /// Take an indexed PNG's palette in its own order (`--keep-palette`).
    keep_palette: bool,
    /// Plane order for `--format planar`; `None` for every other format.
    layout: Option<Layout>,
    output: Option<String>,
    preview: Option<String>,
    force: bool,
    report: Option<String>,
}

/// What `parse_image_args` resolved to.
enum ImageParse {
    /// `-h`/`--help` was present.
    Help,
    /// A validated run.
    Run(Box<ImageArgs>),
}

fn image_command(args: &[String]) -> ExitCode {
    if args.first().is_some_and(|a| a == "lint") {
        return image_lint(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "sprite") {
        return image_sprite(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "descale") {
        return image_descale(&args[1..]);
    }
    match parse_image_args(args) {
        Ok(ImageParse::Help) => {
            println!("{}\n\n{}", image_usage(), exit::POINTER);
            ExitCode::SUCCESS
        }
        Ok(ImageParse::Run(parsed)) => run_image(&parsed),
        Err(msg) => {
            eprintln!("build198x image: {msg}\n\n{}", image_usage());
            ExitCode::from(exit::USAGE)
        }
    }
}

/// `build198x image lint <sprite.png>... --machine <id> [--mask <m.png>]
/// [--size WxH] [--paper <index>] [--mode <m>] [--palette <p>]
/// [--format text|json]` — report where images break what the machine can
/// show, without changing them. The rules live in `build198x-image-lint`,
/// which the converter's pre-pass and @build198x/web share.
fn image_lint(args: &[String]) -> ExitCode {
    use build198x_image_lint::Options as LintOptions;
    let (fmt, args) = match adf_take_format(args) {
        Ok(v) => v,
        Err(e) => return image_lint_arg_error(&e),
    };
    let mut paths: Vec<&String> = Vec::new();
    let mut machine: Option<&String> = None;
    let mut mask: Option<&String> = None;
    let mut mode: Option<&String> = None;
    let mut palette: Option<&String> = None;
    let mut size: Option<(u32, u32)> = None;
    let mut paper: Option<u8> = None;
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let mut value = || {
            i += 1;
            args.get(i).ok_or_else(|| format!("{flag} needs a value"))
        };
        let parsed: Result<(), String> = match flag {
            "--help" | "-h" => {
                println!("{}\n\n{}", image_lint_usage(), exit::POINTER);
                return ExitCode::SUCCESS;
            }
            "--machine" => value().map(|v| machine = Some(v)),
            "--mask" => value().map(|v| mask = Some(v)),
            "--mode" => value().map(|v| mode = Some(v)),
            "--palette" => value().map(|v| palette = Some(v)),
            "--size" => value().and_then(|v| {
                let parse = |s: &str| s.parse::<u32>().ok().filter(|&n| n > 0);
                match v.split_once(['x', 'X']) {
                    Some((w, h)) if parse(w).is_some() && parse(h).is_some() => {
                        size = parse(w).zip(parse(h));
                        Ok(())
                    }
                    _ => Err(format!(
                        "--size takes WIDTHxHEIGHT, such as 16x16, not `{v}`"
                    )),
                }
            }),
            "--paper" => value().and_then(|v| {
                v.parse::<u8>()
                    .map(|n| paper = Some(n))
                    .map_err(|_| format!("--paper takes a palette index, not `{v}`"))
            }),
            other if other.starts_with('-') && other.len() > 1 => {
                Err(format!("unknown flag `{other}`"))
            }
            _ => {
                paths.push(&args[i]);
                Ok(())
            }
        };
        if let Err(e) = parsed {
            return image_lint_arg_error(&e);
        }
        i += 1;
    }
    if paths.is_empty() {
        return image_lint_arg_error("no image given");
    }
    let Some(machine) = machine else {
        return image_lint_arg_error("no machine given (--machine <id>)");
    };
    if mask.is_some() && paths.len() > 1 {
        return image_lint_arg_error("--mask goes with one image, not several");
    }
    let mask_pixels = match mask.map(|path| image_lint_read(path)).transpose() {
        Ok(m) => m,
        Err((code, message)) => {
            eprintln!("{message}");
            return ExitCode::from(code);
        }
    };

    let mut failed: Option<u8> = None;
    let mut found: Vec<(&str, build198x_image_lint::Finding)> = Vec::new();
    for path in paths {
        let image = match image_lint_read(path) {
            Ok(image) => image,
            Err((code, message)) => {
                eprintln!("{message}");
                failed = failed.or(Some(code));
                continue;
            }
        };
        let options = LintOptions {
            mode: mode.map(String::as_str),
            palette: palette.map(String::as_str),
            size,
            paper,
            mask: mask_pixels.as_ref().map(image_lint_pixels),
        };
        match build198x_image_lint::lint(machine, image_lint_pixels(&image), &options) {
            Ok(findings) => found.extend(findings.into_iter().map(|f| (path.as_str(), f))),
            Err(build198x_image_lint::Error::Empty) => {
                eprintln!("build198x image lint: {path}: the image has no pixels");
                failed = failed.or(Some(exit::INPUT));
            }
            Err(e) => return image_lint_arg_error(&e.to_string()),
        }
    }

    match fmt {
        AdfFormat::Text => {
            for (path, f) in &found {
                match f.cell() {
                    Some(c) => println!(
                        "{path}:cell {},{}: {}: {}",
                        c.column,
                        c.row,
                        f.rule(),
                        image_lint_message(f)
                    ),
                    None => println!("{path}: {}: {}", f.rule(), image_lint_message(f)),
                }
            }
        }
        AdfFormat::Json => println!("{}", image_lint_json(machine, &found)),
    }
    // An image that couldn't be read outranks findings: the lint didn't finish.
    match failed {
        Some(code) => ExitCode::from(code),
        None if !found.is_empty() => ExitCode::from(exit::CHECK_FAILED),
        None => ExitCode::SUCCESS,
    }
}

/// An image decoded to RGBA, alpha kept.
struct RgbaImage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

fn image_lint_pixels(image: &RgbaImage) -> build198x_image_lint::Pixels<'_> {
    build198x_image_lint::Pixels {
        width: image.width,
        height: image.height,
        rgba: &image.rgba,
    }
}

/// Reads and decodes one image for `image lint`.
fn image_lint_read(path: &str) -> Result<RgbaImage, (u8, String)> {
    image_read("lint", path)
}

/// Reads and decodes one image for an `image` verb, with the converter's
/// pixel-count cap checked before the full decode.
fn image_read(verb: &str, path: &str) -> Result<RgbaImage, (u8, String)> {
    let fail = |message: String| (exit::INPUT, format!("build198x image {verb}: {message}"));
    let bytes = std::fs::read(path).map_err(|e| fail(format!("cannot read {path}: {e}")))?;
    if let Some((w, h)) = image::ImageReader::new(std::io::Cursor::new(&bytes[..]))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_dimensions().ok())
        && u64::from(w) * u64::from(h) > normalise::MAX_PIXELS
    {
        return Err(fail(format!(
            "cannot decode {path}: {w}x{h} is above the {} pixel cap",
            normalise::MAX_PIXELS
        )));
    }
    let decoded = image::load_from_memory(&bytes)
        .map_err(|e| fail(format!("cannot decode {path}: {e}")))?
        .to_rgba8();
    Ok(RgbaImage {
        width: decoded.width(),
        height: decoded.height(),
        rgba: decoded.into_raw(),
    })
}

fn image_lint_message(f: &build198x_image_lint::Finding) -> String {
    use build198x_image_lint::Finding;
    let hex = |c: mediaspec198x::Rgb| format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b);
    let pixels = |n: u32| {
        if n == 1 {
            "1 pixel".to_owned()
        } else {
            format!("{n} pixels")
        }
    };
    match f {
        Finding::Size {
            width,
            height,
            expected: Some((w, h)),
            ..
        } if (width, height) != (w, h) => {
            format!("the image is {width}x{height}; it should be {w}x{h}")
        }
        Finding::Size {
            width,
            height,
            cell_width,
            cell_height,
            ..
        } => {
            format!("{width}x{height} isn't whole {cell_width}x{cell_height} cells")
        }
        Finding::MaskSize {
            width,
            height,
            mask_width,
            mask_height,
        } => {
            format!(
                "the mask is {mask_width}x{mask_height}, the image {width}x{height}, so it wasn't compared"
            )
        }
        Finding::SeeThrough { pixels: n, .. } => {
            format!(
                "{} not fully opaque; this machine has no see-through pixels, so use a mask",
                pixels(*n)
            )
        }
        Finding::OffPalette {
            colour,
            pixels: n,
            nearest,
            ..
        } => {
            format!(
                "{} of {} not in the palette; the nearest is colour {nearest}",
                pixels(*n),
                hex(*colour)
            )
        }
        Finding::CellColours { colours, .. } => {
            let list: Vec<String> = colours.iter().map(u8::to_string).collect();
            format!(
                "colours {} break the cell's rule: one ink and one paper, from the same BRIGHT half",
                list.join(", ")
            )
        }
        Finding::MaskColours { pixels: n, .. } => {
            format!("{} of the mask neither black nor white", pixels(*n))
        }
        Finding::MaskGap { pixels: n, .. } => {
            format!(
                "{} of the sprite over white in the mask, so the background would show through",
                pixels(*n)
            )
        }
    }
}

fn image_lint_json(machine: &str, found: &[(&str, build198x_image_lint::Finding)]) -> String {
    let findings: Vec<String> = found
        .iter()
        .map(|(path, f)| {
            format!(
                "{{\"path\":\"{}\",{},\"message\":\"{}\"}}",
                json_escape(path),
                f.json_fields(),
                json_escape(&image_lint_message(f))
            )
        })
        .collect();
    format!(
        "{{\"tool_version\":\"{}\",\"machine\":\"{}\",\"findings\":[{}]}}",
        json_escape(env!("CARGO_PKG_VERSION")),
        json_escape(machine),
        findings.join(",")
    )
}

fn image_lint_arg_error(msg: &str) -> ExitCode {
    eprintln!("build198x image lint: {msg}\n\n{}", image_lint_usage());
    ExitCode::from(exit::USAGE)
}

fn image_lint_usage() -> String {
    format!(
        "{name} image lint — check images against what the machine can show\n\n\
         usage:\n\
         \x20 {name} image lint <image.png>... --machine <id> [--mask <mask.png>] [--size WxH]\n\
         \x20     [--paper <index>] [--mode <m>] [--palette <p>] [--format text|json]\n\n\
         Prints path:cell column,row: rule: message for each finding, and never\n\
         changes an image. Spectrum only for now. The rules:\n\
         \x20 size          not whole cells, or not the --size given\n\
         \x20 mask-size     the mask isn't the image's size\n\
         \x20 see-through   a pixel that isn't fully opaque (the Spectrum has none)\n\
         \x20 off-palette   a colour the machine can't show\n\
         \x20 cell-colours  more than one ink and one paper, or mixed BRIGHT halves\n\
         \x20 mask-colours  a mask pixel that's neither black nor white\n\
         \x20 mask-gap      a sprite pixel with white under it in the mask\n\n\
         The mask is black where the sprite covers the background and white\n\
         where it shows through. The sprite's shape is every pixel that isn't\n\
         its paper colour (--paper, black unless given).",
        name = env!("CARGO_PKG_NAME")
    )
}

/// `build198x image sprite <art.png> --machine <id> -o <name> [--mask
/// <mask.png>] [--frame WxH] [--paper <index>] [--profile <p>] [--palette
/// <p>] [--force]` — encode lint-clean art as the machine's sprite bytes. The
/// encoder lives in `build198x-image-lint`, which @build198x/web shares, so a
/// lesson page and this command write the same bytes.
fn image_sprite(args: &[String]) -> ExitCode {
    use build198x_image_lint::{EncodeError, SpriteOptions};
    let mut art: Option<&String> = None;
    let mut machine: Option<&String> = None;
    let mut output: Option<&String> = None;
    let mut mask: Option<&String> = None;
    let mut profile: Option<&String> = None;
    let mut palette: Option<&String> = None;
    let mut frame: Option<(u32, u32)> = None;
    let mut paper: Option<u8> = None;
    let mut force = false;
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let mut value = || {
            i += 1;
            args.get(i).ok_or_else(|| format!("{flag} needs a value"))
        };
        let parsed: Result<(), String> = match flag {
            "--help" | "-h" => {
                println!("{}\n\n{}", image_sprite_usage(), exit::POINTER);
                return ExitCode::SUCCESS;
            }
            "--machine" => value().map(|v| machine = Some(v)),
            "-o" | "--output" => value().map(|v| output = Some(v)),
            "--mask" => value().map(|v| mask = Some(v)),
            "--profile" => value().map(|v| profile = Some(v)),
            "--palette" => value().map(|v| palette = Some(v)),
            "--frame" => value().and_then(|v| {
                let parse = |s: &str| s.parse::<u32>().ok().filter(|&n| n > 0);
                match v.split_once(['x', 'X']) {
                    Some((w, h)) if parse(w).is_some() && parse(h).is_some() => {
                        frame = parse(w).zip(parse(h));
                        Ok(())
                    }
                    _ => Err(format!(
                        "--frame takes WIDTHxHEIGHT, such as 16x16, not `{v}`"
                    )),
                }
            }),
            "--paper" => value().and_then(|v| {
                v.parse::<u8>()
                    .map(|n| paper = Some(n))
                    .map_err(|_| format!("--paper takes a palette index, not `{v}`"))
            }),
            "--force" => {
                force = true;
                Ok(())
            }
            other if other.starts_with('-') && other.len() > 1 => {
                Err(format!("unknown flag `{other}`"))
            }
            _ if art.is_some() => Err("one image at a time; a sheet holds many frames".to_owned()),
            _ => {
                art = Some(&args[i]);
                Ok(())
            }
        };
        if let Err(e) = parsed {
            return image_sprite_arg_error(&e);
        }
        i += 1;
    }
    let Some(art) = art else {
        return image_sprite_arg_error("no image given");
    };
    let Some(machine) = machine else {
        return image_sprite_arg_error("no machine given (--machine <id>)");
    };
    let Some(output) = output else {
        return image_sprite_arg_error("no output given (-o <name>)");
    };
    let path_of = |suffix: &str| PathBuf::from(format!("{output}{suffix}"));
    let mut outputs = vec![path_of(".bin"), path_of(".attr.bin")];
    if mask.is_some() {
        outputs.insert(1, path_of(".mask.bin"));
    }
    if !force && let Some(existing) = outputs.iter().find(|p| p.exists()) {
        eprintln!(
            "build198x image sprite: output {} exists (pass --force to overwrite)",
            existing.display()
        );
        return ExitCode::from(exit::OUTPUT);
    }

    let read = |path: &str| image_read("sprite", path);
    let (image, mask_image) = match (read(art), mask.map(|m| read(m)).transpose()) {
        (Ok(image), Ok(mask_image)) => (image, mask_image),
        (Err((code, message)), _) | (_, Err((code, message))) => {
            eprintln!("{message}");
            return ExitCode::from(code);
        }
    };
    let options = SpriteOptions {
        profile: profile.map(String::as_str),
        palette: palette.map(String::as_str),
        paper,
        mask: mask_image.as_ref().map(image_lint_pixels),
        frame,
    };
    let sprite = match build198x_image_lint::encode_sprite(
        machine,
        image_lint_pixels(&image),
        &options,
    ) {
        Ok(sprite) => sprite,
        Err(EncodeError::Findings(findings)) => {
            for f in &findings {
                match f.cell() {
                    Some(c) => eprintln!(
                        "{art}:cell {},{}: {}: {}",
                        c.column,
                        c.row,
                        f.rule(),
                        image_lint_message(f)
                    ),
                    None => eprintln!("{art}: {}: {}", f.rule(), image_lint_message(f)),
                }
            }
            eprintln!(
                "build198x image sprite: {art} breaks what the machine can show; nothing written \
                     (`build198x image lint` explains each rule)"
            );
            return ExitCode::from(exit::BUILD);
        }
        Err(e @ EncodeError::FrameSize { .. }) => {
            eprintln!("build198x image sprite: {e}; nothing written");
            return ExitCode::from(exit::BUILD);
        }
        Err(EncodeError::Lint(build198x_image_lint::Error::Empty)) => {
            eprintln!("build198x image sprite: {art}: the image has no pixels");
            return ExitCode::from(exit::INPUT);
        }
        Err(e) => return image_sprite_arg_error(&e.to_string()),
    };

    let bitmap: Vec<u8> = sprite
        .frames
        .iter()
        .flat_map(|f| f.bitmap.clone())
        .collect();
    let attributes: Vec<u8> = sprite
        .frames
        .iter()
        .flat_map(|f| f.attributes.clone())
        .collect();
    let mut blocks = vec![(path_of(".bin"), bitmap)];
    if mask.is_some() {
        let masks = sprite
            .frames
            .iter()
            .flat_map(|f| f.mask.clone().unwrap_or_default())
            .collect();
        blocks.push((path_of(".mask.bin"), masks));
    }
    blocks.push((path_of(".attr.bin"), attributes));
    for (path, bytes) in &blocks {
        if let Err(e) = write_atomic(path, bytes) {
            eprintln!("build198x image sprite: {e}");
            return ExitCode::from(exit::OUTPUT);
        }
    }
    println!(
        "{art}: {} frame{} of {}x{}",
        sprite.frames.len(),
        if sprite.frames.len() == 1 { "" } else { "s" },
        sprite.frame_width,
        sprite.frame_height
    );
    for (path, bytes) in &blocks {
        println!("  wrote {} ({} bytes)", path.display(), bytes.len());
    }
    ExitCode::SUCCESS
}

fn image_sprite_arg_error(msg: &str) -> ExitCode {
    eprintln!("build198x image sprite: {msg}\n\n{}", image_sprite_usage());
    ExitCode::from(exit::USAGE)
}

fn image_sprite_usage() -> String {
    format!(
        "{name} image sprite — encode sprite art as the bytes a program draws\n\n\
         usage:\n\
         \x20 {name} image sprite <art.png> --machine <id> -o <name> [--mask <mask.png>]\n\
         \x20     [--frame WxH] [--paper <index>] [--profile <p>] [--palette <p>] [--force]\n\n\
         Writes the machine's sprite blocks as binary files an assembler includes\n\
         with INCBIN. For the Spectrum:\n\
         \x20 <name>.bin       bitmap: rows top to bottom, bytes left to right,\n\
         \x20                  leftmost pixel in bit 7, 1 = ink\n\
         \x20 <name>.mask.bin  mask, with --mask: same order, 0 covers, 1 shows\n\
         \x20 <name>.attr.bin  one attribute byte per 8x8 cell, left to right, then down\n\n\
         --frame cuts a sheet into frames, read across and then down; each file\n\
         holds its block for every frame in that order. Art the machine can't\n\
         show is refused with the lint's findings, and nothing is written.\n\
         Spectrum only for now.",
        name = env!("CARGO_PKG_NAME")
    )
}

/// `build198x image descale <art.png> -o <out.png> [--scale N|XxY | --size
/// WxH] [--mixed refuse|most-common] [--force] [--format text|json]` — reduce
/// enlarged art to one pixel per art pixel. The work is in
/// `build198x-image-lint`, which @build198x/web shares, so the sprite
/// course's editor takes back an enlarged export the same way.
#[allow(clippy::too_many_lines)] // One linear validation pass, as image sprite.
fn image_descale(args: &[String]) -> ExitCode {
    use build198x_image_lint::{DescaleError, DescaleOptions, Grid, Mixed};
    let (fmt, args) = match adf_take_format(args) {
        Ok(v) => v,
        Err(e) => return image_descale_arg_error(&e),
    };
    let mut input: Option<&String> = None;
    let mut output: Option<&String> = None;
    let mut grid: Option<Grid> = None;
    let mut mixed = Mixed::Refuse;
    let mut force = false;
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let mut value = || {
            i += 1;
            args.get(i).ok_or_else(|| format!("{flag} needs a value"))
        };
        let pair = |v: &str| {
            let parse = |s: &str| s.parse::<u32>().ok().filter(|&n| n > 0);
            match v.split_once(['x', 'X']) {
                Some((a, b)) => parse(a).zip(parse(b)),
                None => parse(v).map(|n| (n, n)),
            }
        };
        let parsed: Result<(), String> = match flag {
            "--help" | "-h" => {
                println!("{}\n\n{}", image_descale_usage(), exit::POINTER);
                return ExitCode::SUCCESS;
            }
            "-o" | "--output" => value().map(|v| output = Some(v)),
            "--scale" | "--size" if grid.is_some() => {
                Err("give one of --scale and --size".to_owned())
            }
            "--scale" => value().and_then(|v| match pair(v) {
                Some((x, y)) => {
                    grid = Some(Grid::Scale { x, y });
                    Ok(())
                }
                None => Err(format!(
                    "--scale takes N or XxY, such as 4 or 2x1, not `{v}`"
                )),
            }),
            "--size" => value().and_then(|v| match pair(v).filter(|_| v.contains(['x', 'X'])) {
                Some((width, height)) => {
                    grid = Some(Grid::Size { width, height });
                    Ok(())
                }
                None => Err(format!(
                    "--size takes WIDTHxHEIGHT, such as 16x16, not `{v}`"
                )),
            }),
            "--mixed" => value().and_then(|v| match v.as_str() {
                "refuse" => {
                    mixed = Mixed::Refuse;
                    Ok(())
                }
                "most-common" => {
                    mixed = Mixed::MostCommon;
                    Ok(())
                }
                _ => Err(format!("--mixed takes refuse or most-common, not `{v}`")),
            }),
            "--force" => {
                force = true;
                Ok(())
            }
            other if other.starts_with('-') && other.len() > 1 => {
                Err(format!("unknown flag `{other}`"))
            }
            _ if input.is_some() => Err("one image at a time".to_owned()),
            _ => {
                input = Some(&args[i]);
                Ok(())
            }
        };
        if let Err(e) = parsed {
            return image_descale_arg_error(&e);
        }
        i += 1;
    }
    let Some(input) = input else {
        return image_descale_arg_error("no image given");
    };
    let Some(output) = output else {
        return image_descale_arg_error("no output given (-o <out.png>)");
    };
    let out_path = Path::new(output);
    if aliases_input(out_path, &[input]) {
        eprintln!("build198x image descale: the output {output} is the input; nothing written");
        return ExitCode::from(exit::OUTPUT);
    }
    if !force && out_path.exists() {
        eprintln!("build198x image descale: output {output} exists (pass --force to overwrite)");
        return ExitCode::from(exit::OUTPUT);
    }
    let image = match image_read("descale", input) {
        Ok(image) => image,
        Err((code, message)) => {
            eprintln!("{message}");
            return ExitCode::from(code);
        }
    };
    let options = DescaleOptions {
        grid: grid.unwrap_or_default(),
        mixed,
    };
    let descaled = match build198x_image_lint::descale(image_lint_pixels(&image), &options) {
        Ok(d) => d,
        Err(e) => {
            // The flags refuse a zero scale or size, so an empty result
            // means the image has no pixels.
            let code = match e {
                DescaleError::Empty => exit::INPUT,
                _ => exit::BUILD,
            };
            match fmt {
                AdfFormat::Text => {
                    eprintln!("build198x image descale: {input}: {e}; nothing written");
                    if matches!(
                        e,
                        DescaleError::NotEnlarged { .. } | DescaleError::Mixed { .. }
                    ) {
                        eprintln!(
                            "  pass --size with the art's size, and --mixed most-common to keep \
                             each block's most common colour"
                        );
                    }
                }
                AdfFormat::Json => println!(
                    "{{\"tool_version\":\"{}\",\"input\":\"{}\",{},\"message\":\"{}\"}}",
                    json_escape(env!("CARGO_PKG_VERSION")),
                    json_escape(input),
                    e.json_fields(),
                    json_escape(&e.to_string())
                ),
            }
            return ExitCode::from(code);
        }
    };

    let Some(buffer) =
        image::RgbaImage::from_raw(descaled.width, descaled.height, descaled.rgba.clone())
    else {
        eprintln!("build198x image descale: internal error: the reduced image has the wrong size");
        return ExitCode::from(exit::BUILD);
    };
    let mut png = Vec::new();
    if let Err(e) = buffer.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png) {
        eprintln!("build198x image descale: cannot encode {output}: {e}");
        return ExitCode::from(exit::OUTPUT);
    }
    if let Err(e) = write_atomic(out_path, &png) {
        eprintln!("build198x image descale: {e}");
        return ExitCode::from(exit::OUTPUT);
    }
    match fmt {
        AdfFormat::Text => {
            println!(
                "{input}: {}x{} at {}x{} -> {output}: {}x{}",
                image.width,
                image.height,
                descaled.scale_x,
                descaled.scale_y,
                descaled.width,
                descaled.height
            );
            if descaled.mixed_blocks > 0 {
                let plural = if descaled.mixed_blocks == 1 { "" } else { "s" };
                println!(
                    "  {} block{plural} held more than one colour and took the most common",
                    descaled.mixed_blocks
                );
            }
        }
        AdfFormat::Json => println!(
            "{{\"tool_version\":\"{}\",\"input\":\"{}\",\"output\":\"{}\",\
             \"width\":{},\"height\":{},\"scale\":[{},{}],\"mixed_blocks\":{}}}",
            json_escape(env!("CARGO_PKG_VERSION")),
            json_escape(input),
            json_escape(output),
            descaled.width,
            descaled.height,
            descaled.scale_x,
            descaled.scale_y,
            descaled.mixed_blocks
        ),
    }
    ExitCode::SUCCESS
}

fn image_descale_arg_error(msg: &str) -> ExitCode {
    eprintln!(
        "build198x image descale: {msg}\n\n{}",
        image_descale_usage()
    );
    ExitCode::from(exit::USAGE)
}

fn image_descale_usage() -> String {
    format!(
        "{name} image descale — reduce enlarged art to one pixel per art pixel\n\n\
         usage:\n\
         \x20 {name} image descale <art.png> -o <out.png> [--scale N|XxY | --size WxH]\n\
         \x20     [--mixed refuse|most-common] [--force] [--format text|json]\n\n\
         For art exported at 400% or enlarged for sharing. The grid starts at the\n\
         top-left pixel and every block is the same size; each block becomes one\n\
         pixel of its colour, kept exactly, alpha included.\n\
         \x20 (neither)      find the largest scale, the same across and down, at\n\
         \x20                which every block holds one colour\n\
         \x20 --scale N|XxY  blocks this many pixels wide and high\n\
         \x20 --size WxH     the art's own size; the image must be a whole multiple\n\
         \x20 --mixed        a block of more than one colour means the image was\n\
         \x20                resampled: refuse it (the default), or keep its most\n\
         \x20                common colour, never an average\n\n\
         Art whose shapes all line up with a bigger grid reads as bigger blocks,\n\
         so give --size when you know it. Snapping to a palette and fixing\n\
         see-through edges are other steps: `image lint` reports both.",
        name = env!("CARGO_PKG_NAME")
    )
}

/// Fetch the value following a flag.
fn flag_value(args: &[String], i: usize, flag: &str) -> Result<String, String> {
    args.get(i)
        .cloned()
        .ok_or_else(|| format!("`{flag}` needs a value"))
}

#[allow(clippy::too_many_lines)] // One linear validation pass; splitting it hides the flow.
fn parse_image_args(args: &[String]) -> Result<ImageParse, String> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        return Ok(ImageParse::Help);
    }

    let mut inputs: Vec<String> = Vec::new();
    let mut machine: Option<String> = None;
    let mut format_token: Option<String> = None;
    let mut mode_arg: Option<String> = None;
    let mut palette: Option<String> = None;
    let mut metric_arg: Option<String> = None;
    let mut dither_arg: Option<String> = None;
    let mut strength_arg: Option<String> = None;
    let mut matte_arg: Option<String> = None;
    let mut exhaustive_background = false;
    let mut size_arg: Option<String> = None;
    let mut keep_palette = false;
    let mut layout_arg: Option<String> = None;
    let mut output: Option<String> = None;
    let mut preview: Option<String> = None;
    let mut force = false;
    let mut report: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--machine" => {
                i += 1;
                machine = Some(flag_value(args, i, "--machine")?);
            }
            "--size" => {
                i += 1;
                size_arg = Some(flag_value(args, i, "--size")?);
            }
            "--layout" => {
                i += 1;
                layout_arg = Some(flag_value(args, i, "--layout")?);
            }
            "--format" => {
                i += 1;
                format_token = Some(flag_value(args, i, "--format")?);
            }
            "--mode" => {
                i += 1;
                mode_arg = Some(flag_value(args, i, "--mode")?);
            }
            "--palette" => {
                i += 1;
                palette = Some(flag_value(args, i, "--palette")?);
            }
            "--metric" => {
                i += 1;
                metric_arg = Some(flag_value(args, i, "--metric")?);
            }
            "--dither" => {
                i += 1;
                dither_arg = Some(flag_value(args, i, "--dither")?);
            }
            "--dither-strength" => {
                i += 1;
                strength_arg = Some(flag_value(args, i, "--dither-strength")?);
            }
            "--matte" => {
                i += 1;
                matte_arg = Some(flag_value(args, i, "--matte")?);
            }
            "--exhaustive-background" => exhaustive_background = true,
            "--keep-palette" => keep_palette = true,
            "-o" | "--output" => {
                i += 1;
                output = Some(flag_value(args, i, "--output")?);
            }
            "--preview" => {
                i += 1;
                preview = Some(flag_value(args, i, "--preview")?);
            }
            "--force" => force = true,
            "--report" => {
                i += 1;
                report = Some(flag_value(args, i, "--report")?);
            }
            flag if flag.starts_with('-') && flag.len() > 1 => {
                return Err(format!("unknown flag `{flag}`"));
            }
            path => inputs.push(path.to_owned()),
        }
        i += 1;
    }

    if inputs.is_empty() {
        return Err("no input files given".to_owned());
    }

    let machine = machine.ok_or("`--machine` is required")?;
    let machine_ids: Vec<&str> = mediaspec198x::machines().iter().map(|m| m.id).collect();
    let spec = mediaspec198x::machine(&machine)
        .ok_or_else(|| format!("unknown machine `{machine}` ({})", machine_ids.join(", ")))?;

    let format_token = format_token.ok_or("`--format` is required")?;
    let format = Format::parse(&format_token).ok_or_else(|| {
        format!("unknown format `{format_token}` (scr, koala, art-studio, ilbm, planar)")
    })?;

    if format.machine_id() != spec.id {
        return Err(format!(
            "format `{}` targets machine `{}`, not `{}`",
            format.token(),
            format.machine_id(),
            spec.id
        ));
    }

    let mode = match (format.implied_mode(), mode_arg) {
        (None, None) => "lores-pal".to_owned(),
        (None, Some(m)) => m,
        (Some(implied), None) => implied.to_owned(),
        (Some(implied), Some(_)) => {
            return Err(format!(
                "--mode applies to --format ilbm and planar only (format `{}` implies mode `{implied}`)",
                format.token()
            ));
        }
    };
    let mode_spec = spec.mode(&mode).ok_or_else(|| {
        let names: Vec<&str> = spec.modes.iter().map(|md| md.name).collect();
        format!(
            "unknown mode `{mode}` for {} ({})",
            spec.id,
            names.join(", ")
        )
    })?;

    if let Some(name) = &palette {
        // PaletteModel is non_exhaustive; only Fixed palettes have named
        // interpretations, so anything else (Gamut today) rejects --palette.
        if let PaletteModel::Fixed(list) = spec.palette {
            if !list.iter().any(|p| p.name == name) {
                let names: Vec<&str> = list.iter().map(|p| p.name).collect();
                return Err(format!(
                    "unknown palette interpretation `{name}` for {} ({})",
                    spec.id,
                    names.join(", ")
                ));
            }
        } else {
            return Err(format!(
                "--palette is not available for `{}`: its palette is a generated gamut, not a named interpretation",
                spec.id
            ));
        }
    }

    let metric = match metric_arg.as_deref() {
        None | Some("oklab") => Metric::OkLab,
        Some("weighted-rgb") => Metric::WeightedRgb,
        Some("yuv") => Metric::Yuv,
        Some(other) => {
            return Err(format!(
                "unknown metric `{other}` (oklab, weighted-rgb, yuv)"
            ));
        }
    };

    let strength_given = strength_arg.is_some();
    let strength = match strength_arg {
        None => 32,
        Some(s) => s
            .parse::<u8>()
            .ok()
            .filter(|v| *v <= 64)
            .ok_or_else(|| format!("--dither-strength must be an integer 0..=64, got `{s}`"))?,
    };
    // `--dither none` is sugar for strength 0 — the pipeline's canonical
    // no-dither representation (one field, not two). When `--dither` is
    // absent the pipeline's per-target default applies (ordered8 for cell
    // modes, fs for planar) — the report echoes the resolved mode.
    let (dither, strength) = match dither_arg.as_deref() {
        None => (
            build198x::convert::pipeline::default_dither(mode_spec.constraint),
            strength,
        ),
        Some("ordered8") => (DitherMode::Bayer8, strength),
        Some("ordered4") => (DitherMode::Bayer4, strength),
        Some("fs") => (DitherMode::FloydSteinberg, strength),
        Some("atkinson") => (DitherMode::Atkinson, strength),
        Some("none") => (DitherMode::Bayer8, 0),
        Some(other) => {
            return Err(format!(
                "unknown dither `{other}` (ordered4, ordered8, fs, atkinson, none)"
            ));
        }
    };
    // Error diffusion needs a free-palette target: keyed on the resolved
    // mode's constraint rule, not the format token. (The raw mode token is
    // named here even at strength 0, so the message echoes what was typed.)
    if !dither.is_ordered() && !matches!(mode_spec.constraint, ConstraintRule::Planar { .. }) {
        return Err(format!(
            "--dither {} needs a free-palette (planar) target; cell-constrained formats take ordered4, ordered8, or none",
            dither_mode_token(dither)
        ));
    }

    let matte = match matte_arg {
        None => [0, 0, 0],
        Some(s) => parse_matte(&s)?,
    };

    // Native size keeps art its own size, which only a free-palette target
    // can show: keyed on the resolved mode's constraint rule, like diffusion.
    let size = match size_arg.as_deref() {
        None | Some("screen") => Size::Screen,
        Some("native") => Size::Native,
        Some(other) => return Err(format!("unknown size `{other}` (screen, native)")),
    };
    if size == Size::Native && !matches!(mode_spec.constraint, ConstraintRule::Planar { .. }) {
        return Err(format!(
            "--size native needs a free-palette (planar) target; format `{}` writes whole screens",
            format.token()
        ));
    }

    // A kept palette maps each pixel to its own index, so there is nothing
    // to resample or dither.
    let (dither, strength) = if keep_palette {
        if size != Size::Native {
            return Err(
                "--keep-palette needs --size native: fitting the art to the screen resamples it"
                    .to_owned(),
            );
        }
        if dither_arg.as_deref().is_some_and(|d| d != "none") || strength_given {
            return Err(
                "--keep-palette gives each pixel its own index, with no dithering: drop --dither and --dither-strength"
                    .to_owned(),
            );
        }
        (DitherMode::Bayer8, 0)
    } else {
        (dither, strength)
    };

    let layout = match (format, layout_arg.as_deref()) {
        (Format::Planar, None | Some("planes")) => Some(Layout::Planes),
        (Format::Planar, Some("interleaved")) => Some(Layout::Interleaved),
        (Format::Planar, Some(other)) => {
            return Err(format!("unknown layout `{other}` (planes, interleaved)"));
        }
        (_, None) => None,
        (_, Some(_)) => {
            return Err(format!(
                "--layout applies to --format planar only (format `{}`)",
                format.token()
            ));
        }
    };

    // Exhaustive background search exists only where a global background
    // does: keyed on the resolved mode's constraint rule.
    if exhaustive_background && mode_spec.constraint != ConstraintRule::C64Multicolour {
        return Err(
            "--exhaustive-background applies to C64 multicolour (--format koala) only".to_owned(),
        );
    }

    if inputs.len() > 1 {
        if output.is_some() {
            return Err("`-o/--output` takes a single input (batch outputs default to <stem>.<ext> in the cwd)".to_owned());
        }
        if preview.is_some() {
            return Err("`--preview` takes a single input".to_owned());
        }
    }

    Ok(ImageParse::Run(Box::new(ImageArgs {
        inputs,
        machine,
        format,
        mode,
        palette,
        metric,
        dither,
        strength,
        matte,
        exhaustive_background,
        size,
        keep_palette,
        layout,
        output,
        preview,
        force,
        report,
    })))
}

/// The CLI token for a metric (the report's `options.metric` echoes it).
fn metric_token(metric: Metric) -> &'static str {
    match metric {
        Metric::OkLab => "oklab",
        Metric::WeightedRgb => "weighted-rgb",
        Metric::Yuv => "yuv",
    }
}

/// The CLI token for a dither algorithm, ignoring strength.
fn dither_mode_token(dither: DitherMode) -> &'static str {
    match dither {
        DitherMode::Bayer4 => "ordered4",
        DitherMode::Bayer8 => "ordered8",
        DitherMode::FloydSteinberg => "fs",
        DitherMode::Atkinson => "atkinson",
    }
}

/// The CLI token for a dither selection (the report's `options.dither`
/// echoes it). Strength 0 is the canonical no-dither state, so it reports
/// `none` regardless of the algorithm — a user-passed `--dither-strength 0`
/// legitimately reports `none` too.
fn dither_token(dither: DitherMode, strength: u8) -> &'static str {
    if strength == 0 {
        return "none";
    }
    dither_mode_token(dither)
}

/// Parse `rrggbb` (optional leading `#`) into an RGB triple.
fn parse_matte(s: &str) -> Result<[u8; 3], String> {
    let hex = s.strip_prefix('#').unwrap_or(s);
    let err = || format!("--matte must be six hex digits (rrggbb), got `{s}`");
    if hex.len() != 6 || !hex.is_ascii() {
        return Err(err());
    }
    let channel = |range: core::ops::Range<usize>| {
        hex.get(range)
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
    };
    match (channel(0..2), channel(2..4), channel(4..6)) {
        (Some(r), Some(g), Some(b)) => Ok([r, g, b]),
        _ => Err(err()),
    }
}

/// One input's outcome, as it appears in the report's `files` array.
struct FileEntry {
    input: String,
    ok: bool,
    /// Paths actually written, in write order (native, then preview).
    outputs: Vec<String>,
    /// `(kind, message)`: kind is `decode`, `convert`, or `io`.
    error: Option<(&'static str, String)>,
    warnings: Vec<String>,
    /// `(mean_error, cells_over_threshold)`, present once conversion ran.
    quality: Option<(f32, usize)>,
}

impl FileEntry {
    fn new(input: &str) -> Self {
        Self {
            input: input.to_owned(),
            ok: false,
            outputs: Vec::new(),
            error: None,
            warnings: Vec::new(),
            quality: None,
        }
    }
}

/// The report's top-level `palette` object.
enum PaletteSection {
    Named {
        name: String,
        colours: Vec<Rgb>,
    },
    Generated {
        gamut_bits: u8,
        colours: Vec<Rgb>,
    },
    /// `--keep-palette`: the input's own palette, in its order.
    Kept {
        gamut_bits: u8,
        colours: Vec<Rgb>,
    },
}

/// A conversion's resolved palette: the interpretation name (`None` for
/// generated gamut palettes) and the colours.
type ResolvedPalette = (Option<String>, Vec<Rgb>);

fn run_image(a: &ImageArgs) -> ExitCode {
    // Output-collision pre-scan: resolve every input's output path before
    // any conversion. Two inputs resolving to the same output is a usage
    // error (exit 2, usage on stderr, no report — consistent with the
    // other usage errors): last-write-wins would silently lose a result.
    let natives: Vec<PathBuf> = a
        .inputs
        .iter()
        .map(|input| {
            a.output
                .clone()
                .map_or_else(|| default_output(input, a.format), PathBuf::from)
        })
        .collect();
    for (i, native) in natives.iter().enumerate() {
        if let Some(j) = natives[..i].iter().position(|n| n == native) {
            eprintln!(
                "build198x image: inputs `{}` and `{}` both resolve to output {}\n\n{}",
                a.inputs[j],
                a.inputs[i],
                native.display(),
                image_usage()
            );
            return ExitCode::from(exit::USAGE);
        }
    }

    let mut entries: Vec<FileEntry> = Vec::with_capacity(a.inputs.len());
    let mut first_palette: Option<ResolvedPalette> = None;

    for (input, native) in a.inputs.iter().zip(&natives) {
        let preview = a.preview.clone().map(PathBuf::from);
        let (entry, palette) = process_file(input, native, preview.as_deref(), a);
        if first_palette.is_none() {
            first_palette = palette;
        }
        entries.push(entry);
    }

    let palette_section = palette_section(a, first_palette);
    let report = render_report(a, &palette_section, &entries);

    let ok = entries.iter().filter(|e| e.ok).count();
    eprintln!("build198x image: {ok} ok, {} failed", entries.len() - ok);

    if let Some(path) = &a.report {
        if let Err(msg) = write_atomic(Path::new(path), report.as_bytes()) {
            eprintln!("build198x image: report: {msg}");
            return ExitCode::from(exit::OUTPUT);
        }
    } else {
        print!("{report}");
    }

    ExitCode::from(exit_code(&entries))
}

/// Default output path: input stem + the format's extension, in the cwd.
fn default_output(input: &str, format: Format) -> PathBuf {
    let stem = Path::new(input)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "out".to_owned());
    PathBuf::from(format!("{stem}.{}", format.extension()))
}

/// Map the per-file outcomes to the documented exit codes (see the module
/// doc): 0 all ok; 6 mixed; all-failed picks 3 (all decode), else 5 (any
/// IO), else 4.
fn exit_code(entries: &[FileEntry]) -> u8 {
    let ok = entries.iter().filter(|e| e.ok).count();
    let failed = entries.len() - ok;
    if failed == 0 {
        return 0;
    }
    if ok > 0 {
        return exit::PARTIAL;
    }
    let kinds: Vec<&str> = entries
        .iter()
        .filter_map(|e| e.error.as_ref().map(|(kind, _)| *kind))
        .collect();
    if !kinds.is_empty() && kinds.iter().all(|k| *k == "decode") {
        exit::INPUT
    } else if kinds.contains(&"io") {
        exit::OUTPUT
    } else {
        exit::BUILD
    }
}

/// Convert one input end to end. Returns the report entry plus the
/// conversion's resolved palette — its interpretation name (`None` for
/// generated) and colours — for the report's palette section.
fn process_file(
    input: &str,
    native_out: &Path,
    preview_out: Option<&Path>,
    a: &ImageArgs,
) -> (FileEntry, Option<ResolvedPalette>) {
    let mut entry = FileEntry::new(input);
    let palette_out = (a.format == Format::Planar).then(|| palette_path(native_out));

    for target in std::iter::once(native_out)
        .chain(palette_out.as_deref())
        .chain(preview_out)
    {
        if aliases_input(target, &a.inputs) {
            entry.error = Some((
                "io",
                format!(
                    "output {} is also an input; write to another path",
                    target.display()
                ),
            ));
            return (entry, None);
        }
    }

    // No-clobber check first, before any conversion work.
    if !a.force {
        let mut targets: Vec<&Path> = vec![native_out];
        targets.extend(palette_out.as_deref());
        if let Some(p) = preview_out {
            targets.push(p);
        }
        for target in targets {
            if target.exists() {
                entry.error = Some((
                    "io",
                    format!(
                        "output {} exists (pass --force to overwrite)",
                        target.display()
                    ),
                ));
                return (entry, None);
            }
        }
    }

    let bytes = match std::fs::read(input) {
        Ok(b) => b,
        Err(e) => {
            entry.error = Some(("decode", format!("cannot read {input}: {e}")));
            return (entry, None);
        }
    };
    // Pixel-count cap, probed from the container header BEFORE the full
    // decode: the per-axis cap alone does not bound the total, and a small
    // file declaring enormous dimensions would make the decoder allocate
    // for them (multi-GB RSS from a few-hundred-KB PNG).
    match image::ImageReader::new(std::io::Cursor::new(&bytes[..]))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_dimensions().ok())
    {
        Some((w, h)) if u64::from(w) * u64::from(h) > normalise::MAX_PIXELS => {
            entry.error = Some((
                "decode",
                format!(
                    "cannot decode {input}: {w}x{h} is {} pixels, above the {} pixel cap",
                    u64::from(w) * u64::from(h),
                    normalise::MAX_PIXELS
                ),
            ));
            return (entry, None);
        }
        // Probe failures fall through to the decoder, which reports its
        // own (more specific) decode error.
        _ => {}
    }
    let img = match image::load_from_memory(&bytes) {
        Ok(i) => i,
        Err(e) => {
            entry.error = Some(("decode", format!("cannot decode {input}: {e}")));
            return (entry, None);
        }
    };
    // PNG is the only input format under the byte-identical determinism
    // contract (decisions/determinism-contract.md clause 1); flag anything
    // else as best-effort.
    if image::guess_format(&bytes)
        .map(|f| f != image::ImageFormat::Png)
        .unwrap_or(true)
    {
        entry.warnings.push(
            "non-PNG input: byte-identical output is not guaranteed (determinism contract covers PNG)"
                .to_owned(),
        );
    }
    if gif_is_animated(&bytes) {
        entry
            .warnings
            .push("animated input: first frame used".to_owned());
    }

    let kept_palette = if a.keep_palette {
        match indexed_png_palette(&bytes) {
            Ok(p) => Some(p),
            Err(msg) => {
                entry.error = Some(("decode", format!("{input}: {msg}")));
                return (entry, None);
            }
        }
    } else {
        None
    };
    let opts = Options {
        machine: a.machine.clone(),
        mode: a.mode.clone(),
        interpretation: a.palette.clone(),
        metric: a.metric,
        dither: a.dither,
        strength: a.strength,
        matte: a.matte,
        exhaustive_background: a.exhaustive_background,
        size: a.size,
        kept_palette,
    };
    let conv = match convert(&img, &opts) {
        Ok(c) => c,
        Err(e) => {
            entry.error = Some(("convert", e.to_string()));
            return (entry, None);
        }
    };
    // A kept palette is constrained art by definition: no warning.
    if conv.report.already_constrained && !a.keep_palette {
        entry
            .warnings
            .push("input appears already constrained".to_owned());
    }
    entry.quality = Some((conv.report.mean_error, conv.report.cells_over_threshold));
    let palette = Some((conv.interpretation.clone(), conv.palette.clone()));

    let encoded = match a.layout {
        Some(layout) => encode_planar(&conv, layout).map(|(planes, pal)| (planes, Some(pal))),
        None => encode_native(&conv, a.format).map(|bytes| (bytes, None)),
    };
    let (native_bytes, palette_bytes) = match encoded {
        Ok(b) => b,
        Err(msg) => {
            entry.error = Some(("convert", msg));
            return (entry, palette);
        }
    };
    if let Err(msg) = write_atomic(native_out, &native_bytes) {
        entry.error = Some(("io", msg));
        return (entry, palette);
    }
    entry.outputs.push(native_out.display().to_string());

    if let (Some(path), Some(bytes)) = (palette_out.as_deref(), palette_bytes) {
        // As with the preview: the planes stay in `outputs`, the entry
        // carries the IO error, and the run exits 5/6.
        if let Err(msg) = write_atomic(path, &bytes) {
            entry.error = Some(("io", msg));
            return (entry, palette);
        }
        entry.outputs.push(path.display().to_string());
    }

    if let Some(preview_path) = preview_out {
        let png = match render_preview_png(&conv) {
            Ok(p) => p,
            Err(msg) => {
                entry.error = Some(("convert", msg));
                return (entry, palette);
            }
        };
        // A preview failure after a successful native write is a partial
        // (multi-output) failure: the native path stays in `outputs`, the
        // entry carries the IO error, and the run exits 5/6.
        if let Err(msg) = write_atomic(preview_path, &png) {
            entry.error = Some(("io", msg));
            return (entry, palette);
        }
        entry.outputs.push(preview_path.display().to_string());
    }

    entry.ok = true;
    (entry, palette)
}

/// The palette of an indexed PNG, in its own order, for `--keep-palette`:
/// the PLTE chunk of a PNG whose IHDR gives colour type 3. The image has
/// already decoded, so the chunks are whole.
fn indexed_png_palette(bytes: &[u8]) -> Result<Vec<Rgb>, String> {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    const NOT_INDEXED: &str =
        "--keep-palette needs an indexed PNG (colour type 3): its palette gives the order";
    let mut rest = bytes.strip_prefix(SIGNATURE).ok_or(NOT_INDEXED)?;
    let mut indexed = false;
    while rest.len() >= 12 {
        let len = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        let Some(data) = rest.get(8..8 + len) else {
            break;
        };
        match &rest[4..8] {
            b"IHDR" => indexed = data.get(9) == Some(&3),
            b"PLTE" if indexed => {
                return Ok(data
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|&[r, g, b]| Rgb { r, g, b })
                    .collect());
            }
            b"IDAT" => break,
            _ => {}
        }
        let Some(next) = rest.get(12 + len..) else {
            break;
        };
        rest = next;
    }
    Err(NOT_INDEXED.to_owned())
}

/// Encode the conversion into its native on-disk format.
fn encode_native(conv: &Conversion, format: Format) -> Result<Vec<u8>, String> {
    match format {
        Format::Scr => {
            scr::encode(&conv.to_scr().map_err(|e| e.to_string())?).map_err(|e| e.to_string())
        }
        Format::Koala => {
            koala::encode(&conv.to_koala().map_err(|e| e.to_string())?).map_err(|e| e.to_string())
        }
        Format::ArtStudio => art_studio::encode(&conv.to_art_studio().map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string()),
        Format::Ilbm => ilbm::encode(
            &conv.to_ilbm().map_err(|e| e.to_string())?,
            ilbm::Compression::ByteRun1,
        )
        .map_err(|e| e.to_string()),
        Format::Planar => encode_planar(conv, Layout::Planes).map(|(planes, _)| planes),
    }
}

/// Encode an Amiga conversion as raw bitplanes in `layout` order, plus its
/// palette as big-endian `$0RGB` words padded to `2^planes` entries.
///
/// The planes come from the ILBM codec itself, encoded uncompressed and
/// read back with `decode_planar`, so the bit layout has one
/// implementation (`decisions/demand-gate-amiga-planar.md`).
fn encode_planar(conv: &Conversion, layout: Layout) -> Result<(Vec<u8>, Vec<u8>), String> {
    let image = conv.to_ilbm().map_err(|e| e.to_string())?;
    let iff = ilbm::encode(&image, ilbm::Compression::None).map_err(|e| e.to_string())?;
    let planar = ilbm::decode_planar(&iff).map_err(|e| e.to_string())?;

    let n_planes = planar.n_planes();
    let planes: Vec<&[u8]> = (0..n_planes).filter_map(|p| planar.plane(p)).collect();
    if planes.len() != usize::from(n_planes) {
        return Err("internal error: decoded ILBM is missing a plane".to_owned());
    }
    let mut bytes = Vec::with_capacity(planar.plane_len() * planes.len());
    match layout {
        Layout::Planes => planes
            .iter()
            .for_each(|plane| bytes.extend_from_slice(plane)),
        Layout::Interleaved => {
            let row = planar.row_bytes();
            for y in 0..usize::from(planar.height()) {
                for plane in &planes {
                    bytes.extend_from_slice(&plane[y * row..(y + 1) * row]);
                }
            }
        }
    }

    // The quantiser puts every gun on the 4-bit grid as `level * 17`, so
    // `>> 4` recovers the level exactly.
    let registers = 1usize << n_planes;
    let mut palette = Vec::with_capacity(registers * 2);
    for i in 0..registers {
        let word = planar.palette().get(i).map_or(0u16, |&[r, g, b]| {
            (u16::from(r >> 4) << 8) | (u16::from(g >> 4) << 4) | u16::from(b >> 4)
        });
        palette.extend_from_slice(&word.to_be_bytes());
    }
    Ok((bytes, palette))
}

/// Where `--format planar` writes its palette: `<stem>.pal.bin` beside the
/// planes (`font.bin` → `font.pal.bin`).
fn palette_path(native_out: &Path) -> PathBuf {
    let stem = native_out
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "out".to_owned());
    native_out.with_file_name(format!("{stem}.pal.bin"))
}

/// Render the converted result through its resolved palette to PNG bytes —
/// a diagnostic of this conversion, per `decisions/play198x-boundary.md`.
///
/// The preview is **PAR-corrected to display proportions**: each mode pixel
/// is duplicated by the mode's `pixel_aspect` from mediaspec198x — pure integer
/// duplication, no resampling. C64 multicolour (2:1) doubles each pixel
/// horizontally (160×200 mode pixels → 320×200 PNG); Amiga hires (1:2)
/// doubles each row (640×256 → 640×512); square-pixel modes emit 1:1.
fn render_preview_png(conv: &Conversion) -> Result<Vec<u8>, String> {
    let mode = mediaspec198x::machine(&conv.machine_id)
        .and_then(|m| m.mode(&conv.mode_name))
        .ok_or_else(|| {
            format!(
                "cannot render preview: unknown machine/mode `{}`/`{}`",
                conv.machine_id, conv.mode_name
            )
        })?;
    let sx = u32::from(mode.pixel_aspect.horizontal);
    let sy = u32::from(mode.pixel_aspect.vertical);
    let out_w = conv.width * sx;
    let out_h = conv.height * sy;

    let row_len = conv.width as usize;
    let mut rgb = Vec::with_capacity(out_w as usize * out_h as usize * 3);
    for row in conv.pixels.chunks(row_len.max(1)) {
        let mut line = Vec::with_capacity(out_w as usize * 3);
        for &idx in row {
            let c = conv
                .palette
                .get(usize::from(idx))
                .copied()
                .unwrap_or(Rgb { r: 0, g: 0, b: 0 });
            for _ in 0..sx {
                line.extend_from_slice(&[c.r, c.g, c.b]);
            }
        }
        for _ in 0..sy {
            rgb.extend_from_slice(&line);
        }
    }
    let mut out = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut out);
    image::ImageEncoder::write_image(encoder, &rgb, out_w, out_h, image::ExtendedColorType::Rgb8)
        .map_err(|e| format!("cannot encode preview PNG: {e}"))?;
    Ok(out)
}

/// Does this byte stream hold an animated (multi-frame) GIF?
fn gif_is_animated(bytes: &[u8]) -> bool {
    use image::AnimationDecoder;
    if !bytes.starts_with(b"GIF8") {
        return false;
    }
    let Ok(decoder) = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)) else {
        return false;
    };
    decoder.into_frames().take(2).filter_map(Result::ok).count() > 1
}

/// Whether writing `output` would replace one of `inputs`. Canonical paths
/// catch other spellings of the same file and a symlink to it. `--force`
/// replaces an existing output; it never licenses destroying an input.
fn aliases_input<P: AsRef<Path>>(output: &Path, inputs: &[P]) -> bool {
    let Ok(output) = output.canonicalize() else {
        return false;
    };
    inputs.iter().any(|input| {
        input
            .as_ref()
            .canonicalize()
            .is_ok_and(|input| input == output)
    })
}

/// Write `bytes` to `path` atomically: temp file in the destination
/// directory, then rename. A failed run never leaves a truncated output.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_atomic_with_replace(path, bytes, true)
}

fn write_atomic_with_replace(path: &Path, bytes: &[u8], replace: bool) -> Result<(), String> {
    use std::io::Write as _;

    let dir = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "out".to_owned());
    let tmp = dir.join(format!(
        ".{file_name}.tmp.{}.{}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = std::fs::File::create_new(&tmp)
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    let written = file.write_all(bytes);
    drop(file);

    let committed = written.and_then(|()| {
        if replace {
            std::fs::rename(&tmp, path)
        } else {
            // A hard link publishes complete bytes and fails if another
            // process has claimed the destination since the earlier check.
            std::fs::hard_link(&tmp, path)
        }
    });
    if !replace || committed.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }

    match committed {
        Err(e) if !replace && e.kind() == std::io::ErrorKind::AlreadyExists => Err(format!(
            "{} exists (pass --force to replace it)",
            path.display()
        )),
        result => result.map_err(|e| format!("cannot write {}: {e}", path.display())),
    }
}

/// Resolve the report's top-level palette object from the first
/// conversion's resolved palette: named palettes echo its interpretation
/// name and colours (falling back to the spec's pinned default when no
/// conversion ran); generated palettes are per image, so the colours echo
/// the first successful conversion (empty when none succeeded).
fn palette_section(a: &ImageArgs, conv: Option<ResolvedPalette>) -> PaletteSection {
    let spec = mediaspec198x::machine(&a.machine);
    match spec.map(|m| &m.palette) {
        Some(PaletteModel::Gamut { bits_per_gun }) if a.keep_palette => PaletteSection::Kept {
            gamut_bits: *bits_per_gun,
            colours: conv.map(|(_, colours)| colours).unwrap_or_default(),
        },
        Some(PaletteModel::Gamut { bits_per_gun }) => PaletteSection::Generated {
            gamut_bits: *bits_per_gun,
            colours: conv.map(|(_, colours)| colours).unwrap_or_default(),
        },
        // Fixed palettes (and unknown machines) take the named path;
        // PaletteModel is non_exhaustive, so this arm is the catch-all.
        _ => {
            if let Some((Some(name), colours)) = conv {
                return PaletteSection::Named { name, colours };
            }
            // No conversion resolved a palette (every input failed first):
            // derive the same name and colours from the spec.
            let name = a
                .palette
                .clone()
                .or_else(|| {
                    spec.and_then(|m| m.default_interpretation)
                        .map(str::to_owned)
                })
                .unwrap_or_default();
            let colours = spec
                .and_then(|m| m.interpretation(&name))
                .map(|p| p.colours.to_vec())
                .unwrap_or_default();
            PaletteSection::Named { name, colours }
        }
    }
}

// --- JSON emission (hand-rolled; keys in fixed, documented order) --------

/// Escape a string for a JSON string literal.
fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

/// Render a one-line JSON array of strings.
fn json_string_array(items: &[String]) -> String {
    let inner: Vec<String> = items
        .iter()
        .map(|i| format!("\"{}\"", json_escape(i)))
        .collect();
    format!("[{}]", inner.join(", "))
}

/// `rrggbb` for a palette colour.
fn hex_colour(c: Rgb) -> String {
    format!("{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

/// Render the full JSON report. Key order is fixed and golden-tested:
/// `converter_version`, `mediaspec_version`, `machine`, `mode`, `format`,
/// `palette`, `options`, `files`, `summary` — all always present.
///
/// Conditional keys (see the module docs § JSON report schema): per file,
/// `error` appears only on failure and `quality` only once conversion ran;
/// `warnings` is always present but may be empty. The top-level `palette`
/// reflects the first successful conversion (spec-default fallback for
/// named palettes, empty colours for generated ones).
fn render_report(a: &ImageArgs, palette: &PaletteSection, entries: &[FileEntry]) -> String {
    let mut s = String::with_capacity(2048);
    s.push_str("{\n");
    s.push_str(&format!(
        "  \"converter_version\": \"{}\",\n",
        json_escape(env!("CARGO_PKG_VERSION"))
    ));
    s.push_str(&format!(
        "  \"mediaspec_version\": \"{}\",\n",
        json_escape(mediaspec198x::VERSION)
    ));
    s.push_str(&format!(
        "  \"machine\": \"{}\",\n",
        json_escape(&a.machine)
    ));
    s.push_str(&format!("  \"mode\": \"{}\",\n", json_escape(&a.mode)));
    s.push_str(&format!("  \"format\": \"{}\",\n", a.format.token()));

    s.push_str("  \"palette\": {\n");
    match palette {
        PaletteSection::Named { name, colours } => {
            s.push_str("    \"kind\": \"named\",\n");
            s.push_str(&format!("    \"name\": \"{}\",\n", json_escape(name)));
            let hex: Vec<String> = colours.iter().map(|&c| hex_colour(c)).collect();
            s.push_str(&format!("    \"colours\": {}\n", json_string_array(&hex)));
        }
        PaletteSection::Generated {
            gamut_bits,
            colours,
        }
        | PaletteSection::Kept {
            gamut_bits,
            colours,
        } => {
            let kind = if matches!(palette, PaletteSection::Kept { .. }) {
                "kept"
            } else {
                "generated"
            };
            s.push_str(&format!("    \"kind\": \"{kind}\",\n"));
            s.push_str(&format!("    \"gamut_bits\": {gamut_bits},\n"));
            let hex: Vec<String> = colours.iter().map(|&c| hex_colour(c)).collect();
            s.push_str(&format!("    \"colours\": {}\n", json_string_array(&hex)));
        }
    }
    s.push_str("  },\n");

    s.push_str("  \"options\": {\n");
    s.push_str(&format!(
        "    \"metric\": \"{}\",\n",
        metric_token(a.metric)
    ));
    s.push_str(&format!(
        "    \"dither\": \"{}\",\n",
        dither_token(a.dither, a.strength)
    ));
    s.push_str(&format!("    \"strength\": {},\n", a.strength));
    s.push_str(&format!(
        "    \"matte\": \"{}\",\n",
        hex_colour(Rgb {
            r: a.matte[0],
            g: a.matte[1],
            b: a.matte[2]
        })
    ));
    s.push_str(&format!("    \"force\": {},\n", a.force));
    // `size` and `layout` appear only where the flags apply, so Spectrum
    // and C64 reports keep their shape.
    let mut tail: Vec<String> = vec![format!(
        "    \"exhaustive_background\": {}",
        a.exhaustive_background
    )];
    if matches!(a.format, Format::Ilbm | Format::Planar) {
        tail.push(format!("    \"size\": \"{}\"", size_token(a.size)));
    }
    if let Some(layout) = a.layout {
        tail.push(format!("    \"layout\": \"{}\"", layout.token()));
    }
    if a.keep_palette {
        tail.push("    \"keep_palette\": true".to_owned());
    }
    s.push_str(&tail.join(",\n"));
    s.push('\n');
    s.push_str("  },\n");

    s.push_str("  \"files\": [\n");
    for (i, e) in entries.iter().enumerate() {
        s.push_str("    {\n");
        s.push_str(&format!(
            "      \"input\": \"{}\",\n",
            json_escape(&e.input)
        ));
        s.push_str(&format!(
            "      \"status\": \"{}\",\n",
            if e.ok { "ok" } else { "error" }
        ));
        s.push_str(&format!(
            "      \"outputs\": {},\n",
            json_string_array(&e.outputs)
        ));
        if let Some((kind, message)) = &e.error {
            s.push_str("      \"error\": {\n");
            s.push_str(&format!("        \"kind\": \"{}\",\n", json_escape(kind)));
            s.push_str(&format!(
                "        \"message\": \"{}\"\n",
                json_escape(message)
            ));
            s.push_str("      },\n");
        }
        s.push_str(&format!(
            "      \"warnings\": {}",
            json_string_array(&e.warnings)
        ));
        if let Some((mean_error, over)) = e.quality {
            s.push_str(",\n      \"quality\": {\n");
            s.push_str(&format!("        \"mean_error\": {mean_error:.6},\n"));
            s.push_str(&format!("        \"cells_over_threshold\": {over}\n"));
            s.push_str("      }\n");
        } else {
            s.push('\n');
        }
        s.push_str(if i + 1 == entries.len() {
            "    }\n"
        } else {
            "    },\n"
        });
    }
    s.push_str("  ],\n");

    let ok = entries.iter().filter(|e| e.ok).count();
    s.push_str("  \"summary\": {\n");
    s.push_str(&format!("    \"ok\": {ok},\n"));
    s.push_str(&format!("    \"failed\": {}\n", entries.len() - ok));
    s.push_str("  }\n}\n");
    s
}

// --- the beeper subcommand -------------------------------------------------

/// `build198x beeper <input.bpr> [--out-dir <dir>] [--wav] [--asm] [--force]`
///
/// Parses a phrase notation file and writes one preview WAV per phrase plus
/// one assembly file of phrase blocks. With neither `--wav` nor `--asm`,
/// both are written (the record's "same input, two outputs"). Exit codes
/// follow the shared table ([`exit`]): a notation that won't parse is 3, a
/// pitch or duration out of the routine's range is 4.
fn beeper_command(args: &[String]) -> ExitCode {
    let mut input: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut want_wav = false;
    let mut want_asm = false;
    let mut force = false;
    let mut repeats: u32 = 1;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                println!("{}\n\n{}", beeper_usage(), exit::POINTER);
                return ExitCode::SUCCESS;
            }
            "--wav" => want_wav = true,
            "--asm" => want_asm = true,
            "--force" => force = true,
            "--repeat" => {
                i += 1;
                let parsed = args.get(i).and_then(|n| n.parse::<u32>().ok());
                let Some(n) = parsed.filter(|n| (1..=100).contains(n)) else {
                    eprintln!(
                        "build198x beeper: --repeat needs a count 1-100\n\n{}",
                        beeper_usage()
                    );
                    return ExitCode::from(exit::USAGE);
                };
                repeats = n;
            }
            "--out-dir" => {
                i += 1;
                let Some(dir) = args.get(i) else {
                    eprintln!(
                        "build198x beeper: --out-dir needs a path\n\n{}",
                        beeper_usage()
                    );
                    return ExitCode::from(exit::USAGE);
                };
                out_dir = Some(PathBuf::from(dir));
            }
            flag if flag.starts_with('-') => {
                eprintln!(
                    "build198x beeper: unknown flag `{flag}`\n\n{}",
                    beeper_usage()
                );
                return ExitCode::from(exit::USAGE);
            }
            path => {
                if input.replace(PathBuf::from(path)).is_some() {
                    eprintln!(
                        "build198x beeper: one input file only\n\n{}",
                        beeper_usage()
                    );
                    return ExitCode::from(exit::USAGE);
                }
            }
        }
        i += 1;
    }
    let Some(input) = input else {
        eprintln!(
            "build198x beeper: an input .bpr file is required\n\n{}",
            beeper_usage()
        );
        return ExitCode::from(exit::USAGE);
    };
    if !want_wav && !want_asm {
        want_wav = true;
        want_asm = true;
    }
    let out_dir = out_dir.unwrap_or_else(|| {
        input
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    });

    let source = match std::fs::read_to_string(&input) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("build198x beeper: cannot read {}: {e}", input.display());
            return ExitCode::from(exit::INPUT);
        }
    };
    let phrases = match build198x::beeper::notation::parse(&source) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("build198x beeper: {}: {e}", input.display());
            return ExitCode::from(exit::INPUT);
        }
    };
    if phrases.is_empty() {
        eprintln!("build198x beeper: {} contains no phrases", input.display());
        return ExitCode::from(exit::INPUT);
    }

    // Plan outputs, then no-clobber check before any work (house rule).
    let asm_path = out_dir.join(format!(
        "{}.asm",
        input
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "phrases".to_owned())
    ));
    let mut planned: Vec<PathBuf> = Vec::new();
    if want_wav {
        planned.extend(
            phrases
                .iter()
                .map(|p| out_dir.join(format!("{}.wav", p.name))),
        );
    }
    if want_asm {
        planned.push(asm_path.clone());
    }
    if !force {
        for path in &planned {
            if path.exists() {
                eprintln!(
                    "build198x beeper: {} exists — pass --force to overwrite",
                    path.display()
                );
                return ExitCode::from(exit::OUTPUT);
            }
        }
    }

    let mut written: Vec<String> = Vec::new();
    if want_wav {
        for phrase in &phrases {
            let bytes = match build198x::beeper::wav::render_repeated(phrase, repeats) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("build198x beeper: phrase {}: {e}", phrase.name);
                    return ExitCode::from(exit::BUILD);
                }
            };
            let path = out_dir.join(format!("{}.wav", phrase.name));
            if let Err(e) = write_atomic(&path, &bytes) {
                eprintln!("build198x beeper: {e}");
                return ExitCode::from(exit::OUTPUT);
            }
            written.push(path.display().to_string());
        }
    }
    if want_asm {
        let block = match build198x::beeper::asm::emit_all(&phrases) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("build198x beeper: {e}");
                return ExitCode::from(exit::BUILD);
            }
        };
        if let Err(e) = write_atomic(&asm_path, block.as_bytes()) {
            eprintln!("build198x beeper: {e}");
            return ExitCode::from(exit::OUTPUT);
        }
        written.push(asm_path.display().to_string());
    }

    // Report: small, flat, fixed key order, matching the house JSON stance.
    let phrase_names: Vec<String> = phrases.iter().map(|p| p.name.clone()).collect();
    println!(
        "{{\"converter_version\": \"{}\", \"tool\": \"beeper\", \"input\": \"{}\", \"phrases\": {}, \"outputs\": {}}}",
        env!("CARGO_PKG_VERSION"),
        json_escape(&input.display().to_string()),
        json_string_array(&phrase_names),
        json_string_array(&written),
    );
    ExitCode::SUCCESS
}

fn beeper_usage() -> &'static str {
    "build198x beeper — Spectrum beeper phrases: notation in, audition WAV + phrase asm out\n\
     \n\
     usage:\n\
     \x20 build198x beeper <input.bpr> [--out-dir <dir>] [--wav] [--asm] [--force]\n\
     \n\
     flags:\n\
     \x20 --out-dir <dir>  where outputs go (default: beside the input)\n\
     \x20 --wav            write <phrase>.wav previews only\n\
     \x20 --asm            write <input-stem>.asm phrase blocks only\n\
     \x20 --force          overwrite existing outputs\n\
     \x20 --repeat <n>     play each phrase n times in its WAV (loop-point\n\
     \x20                  audition; the emitted assembly stays one pass)\n\
     \n\
     with neither --wav nor --asm, both are written. The emitted blocks\n\
     target the Gloaming-style beep/rest routines (B cycles, C delay), which\n\
     stay hand-written in the curriculum — this tool emits phrases only."
}

// --- usage ----------------------------------------------------------------

fn top_usage() -> String {
    format!(
        "{name} — the 198x build-tools pipeline\n\n\
         usage:\n\
         \x20 {name} image <input.png> [more inputs...] --machine <id> --format <f> [options]\n\
         \x20 {name} image lint <image.png>... --machine <id> [--mask <mask.png>] [--size WxH]\n\
         \x20 {name} image sprite <art.png> --machine <id> -o <name> [--mask <mask.png>] [--frame WxH]\n\
         \x20 {name} image descale <art.png> -o <out.png> [--scale N|XxY | --size WxH]\n\
         \x20 {name} tiles --machine <id> --palettes <file> --screen <art.png> -o <dir> --name <name>\n\
         \x20 {name} tiles decode --machine <id> --chr <file.chr> --palettes <file.pal> -o <dir> [maps]\n\
         \x20 {name} beeper <input.bpr> [--out-dir <dir>] [--wav] [--asm] [--force]\n\
         \x20 {name} adf <exe> -o <out.adf> [--screen <picture.iff>] [--volume <label>] [--name <file>]\n\
         \x20 {name} hdf create <out.hdf> [--label <name>] [--add <host>[=<guest>]]\n\
         \x20 {name} basic <in.bas> --machine <id> -o <out> [--name <name>] [--no-autorun]\n\
         \x20 {name} basic lint <in.bas>... --machine <id> [--fix]\n\
         \x20 {name} plus3 --code <code.bin> --load-address <decimal> -o <out.dsk> [--screen <s.scr>] [--basic <loader.bas>]\n\
         \x20 {name} dfs --code <code.bin> --load-address <decimal> | --basic <in.bas> -o <out.ssd>\n\
         \x20 {name} d64 --code <game.prg> | --basic <in.bas> -o <out.d64>\n\
         \x20 {name} crt --code <game.prg> -o <out.crt>\n\
         \x20 {name} amsdos --code <code.bin> --load-address <decimal> | --basic <in.bas> -o <out.dsk>\n\
         \x20 {name} msxdos --code <code.bin> --load-address <decimal> | --basic <in.bas> -o <out.dsk>\n\
         \x20 {name} gemdos --program <game.prg> [--screen <picture>] -o <out.st>\n\
         \x20 {name} tape --machine <id> --code <code.bin> --load-address <decimal> -o <out.tap> [--screen <s.scr>] [--basic <loader.bas>]\n\
         \x20 {name} --version\n\
         \x20 {name} --help\n\n\
         run `{name} <command> --help` for each command's flags.\n\n\
         {table}",
        name = env!("CARGO_PKG_NAME"),
        table = exit::TABLE
    )
}

fn image_usage() -> &'static str {
    "build198x image — convert images to retro native screen formats\n\
     \n\
     usage:\n\
     \x20 build198x image <input.png> [more inputs...] --machine <id> --format <f> [options]\n\
     \n\
     machine / format pairings:\n\
     \x20 sinclair-zx-spectrum   scr          (mode: standard)\n\
     \x20 commodore-c64          koala        (mode: multicolour-bitmap)\n\
     \x20 commodore-c64          art-studio   (mode: hires-bitmap)\n\
     \x20 commodore-amiga-ocs    ilbm         (--mode lores-pal|lores-ntsc|hires-pal|hires-ntsc,\n\
     \x20                                      default lores-pal)\n\
     \x20 commodore-amiga-ocs    planar       (raw bitplanes + <stem>.pal.bin; --mode as ilbm)\n\
     \n\
     options:\n\
     \x20 --machine <id>             target machine (required)\n\
     \x20 --format <f>               scr | koala | art-studio | ilbm | planar (required)\n\
     \x20 --mode <m>                 ilbm/planar only: Amiga screen mode (default lores-pal)\n\
     \x20 --size <s>                 ilbm/planar only: screen (fit to the screen, default)\n\
     \x20                            or native (keep the art's own size, no resampling)\n\
     \x20 --keep-palette             ilbm/planar with --size native: take an indexed PNG's\n\
     \x20                            palette in its own order; each pixel keeps its index\n\
     \x20 --layout <l>               planar only: planes (each whole plane in turn, default)\n\
     \x20                            or interleaved (one row of every plane in turn)\n\
     \x20 --palette <name>           palette interpretation (fixed-palette machines only;\n\
     \x20                            default: the spec's pinned default, emu198x-v1)\n\
     \x20 --metric <m>               oklab | weighted-rgb | yuv (default oklab)\n\
     \x20 --dither <d>               ordered4 | ordered8 | fs | atkinson | none\n\
     \x20                            (default per target: ordered8 for the cell-constrained\n\
     \x20                            formats scr/koala/art-studio, fs for ilbm/planar;\n\
     \x20                            fs/atkinson are ilbm/planar only)\n\
     \x20 --dither-strength <0..64>  dither strength (default 32; 0 disables dithering\n\
     \x20                            and reports as `none`)\n\
     \x20 --matte <rrggbb>           matte under alpha + letterbox colour (default 000000)\n\
     \x20 --exhaustive-background    koala only: try every background colour (16x cost)\n\
     \x20 -o, --output <path>        output path (single input only;\n\
     \x20                            default: <input stem>.<ext> in the cwd)\n\
     \x20 --preview <path.png>       also render the converted result to a PNG preview\n\
     \x20                            at display proportions (mode pixels duplicated by\n\
     \x20                            the mode's pixel aspect; single input only)\n\
     \x20 --force                    overwrite existing outputs\n\
     \x20 --report <path>            write the JSON report to a file instead of stdout\n\
     \n\
     Outputs are written atomically (temp file + rename) and never overwrite\n\
     an existing file without --force. Animated GIFs convert their first\n\
     frame (the image crate's default) with a warning in the report. Batch\n\
     runs continue past per-file errors and report per-file status.\n\
     The JSON report's schema (always-present vs conditional keys) is\n\
     documented in the CLI module docs (crates/build198x/src/main.rs).\n\
     A batch where every input failed exits 3 if every failure was a decode\n\
     failure, else 5 if any was an output failure, else 4."
}

/// The output format for the adf verbs: human text (default) or one JSON line.
/// (`Format` is already taken by the image command, hence `AdfFormat`.)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AdfFormat {
    Text,
    Json,
}

/// Pull `--format <text|json>` from an adf argument list, returning the format
/// and the remaining arguments. Defaults to text. Errors on a bad/missing value.
fn adf_take_format(args: &[String]) -> Result<(AdfFormat, Vec<String>), String> {
    let mut fmt = AdfFormat::Text;
    let mut rest = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--format" {
            i += 1;
            match args.get(i).map(String::as_str) {
                Some("text") => fmt = AdfFormat::Text,
                Some("json") => fmt = AdfFormat::Json,
                Some(other) => {
                    return Err(format!("unknown format `{other}` (use text or json)"));
                }
                None => return Err("--format needs a value (text or json)".to_owned()),
            }
        } else {
            rest.push(args[i].clone());
        }
        i += 1;
    }
    Ok((fmt, rest))
}

/// `build198x adf` — master, create, verify, inspect, or extract from an Amiga ADF.
/// A leading `master`/`create`/`verify`/`info`/`extract` selects the verb; a bare exe is an implicit master,
/// preserving the pre-verb `build198x adf <exe> -o <out.adf>` interface.
fn adf_command(args: &[String]) -> ExitCode {
    match args.first().map(String::as_str) {
        Some("--help" | "-h") => {
            println!("{}\n\n{}", adf_usage(), exit::POINTER);
            ExitCode::SUCCESS
        }
        Some("master") => adf_dispatch_master(&args[1..]),
        Some("create") => adf_create(&args[1..]),
        Some("verify") => adf_verify(&args[1..]),
        Some("info") => adf_info(&args[1..]),
        Some("extract") => adf_extract(&args[1..]),
        _ => adf_dispatch_master(args),
    }
}

/// Strip `--format` from a master argument list, then master. Split out so
/// `adf_master`'s body keeps iterating an already-clean list.
fn adf_dispatch_master(args: &[String]) -> ExitCode {
    match adf_take_format(args) {
        Ok((fmt, rest)) => adf_master(&rest, fmt),
        Err(e) => adf_arg_error(&e),
    }
}

/// `build198x adf [master] <exe> -o <out.adf> [--volume <label>] [--name <file>]`
/// — master a Kickstart-1.x hunk executable into a bootable floppy (OFS DD unless
/// `--ffs`/`--hd` say otherwise). The
/// argument list is already `--format`-stripped by the dispatcher.
fn adf_master(args: &[String], fmt: AdfFormat) -> ExitCode {
    let mut exe_path: Option<&String> = None;
    let mut out_path: Option<&String> = None;
    let mut screen_path: Option<&String> = None;
    let mut volume: Option<String> = None;
    let mut name: Option<String> = None;
    let mut protect = 0;
    let mut fs = adf::FileSystem::Ofs;
    let mut force = false;
    let mut geometry = adf::DD;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                println!("{}\n\n{}", adf_master_usage(), exit::POINTER);
                return ExitCode::SUCCESS;
            }
            "--ffs" => fs = adf::FileSystem::Ffs,
            "--ofs" => fs = adf::FileSystem::Ofs,
            "--dd" => geometry = adf::DD,
            "--hd" => geometry = adf::HD,
            "--force" => force = true,
            "-o" | "--output" => {
                i += 1;
                match args.get(i) {
                    Some(v) => out_path = Some(v),
                    None => return adf_arg_error("-o needs a path"),
                }
            }
            "--volume" => {
                i += 1;
                match args.get(i) {
                    Some(v) => volume = Some(v.clone()),
                    None => return adf_arg_error("--volume needs a label"),
                }
            }
            "--name" => {
                i += 1;
                match args.get(i) {
                    Some(v) => name = Some(v.clone()),
                    None => return adf_arg_error("--name needs a value"),
                }
            }
            "--screen" => {
                i += 1;
                match args.get(i) {
                    Some(v) => screen_path = Some(v),
                    None => return adf_arg_error("--screen needs an IFF picture"),
                }
            }
            "--protect" => {
                i += 1;
                match args.get(i) {
                    Some(v) => match adf_parse_protection(v) {
                        Ok(bits) => protect = bits,
                        Err(e) => return adf_arg_error(&e),
                    },
                    None => return adf_arg_error("--protect needs RWED letters"),
                }
            }
            other if other.starts_with('-') => {
                return adf_arg_error(&format!("unknown flag `{other}`"));
            }
            _ => {
                if exe_path.is_some() {
                    return adf_arg_error("more than one executable given");
                }
                exe_path = Some(&args[i]);
            }
        }
        i += 1;
    }

    let Some(exe_path) = exe_path else {
        return adf_arg_error("no executable given");
    };
    let Some(out_path) = out_path else {
        return adf_arg_error("no output path given (-o <out.adf>)");
    };

    let exe = match std::fs::read(exe_path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("build198x adf: cannot read {exe_path}: {e}");
            return ExitCode::from(exit::INPUT);
        }
    };

    let title = match screen_path.map(|path| (path, std::fs::read(path))) {
        None => None,
        Some((path, Err(e))) => {
            eprintln!("build198x adf: cannot read {path}: {e}");
            return ExitCode::from(exit::INPUT);
        }
        Some((path, Ok(picture))) => match amiga_title::program(&picture) {
            Ok(title) => Some(title),
            Err(e) => {
                eprintln!("build198x adf: {path}: {}", e.message);
                return ExitCode::from(exit::INPUT);
            }
        },
    };

    // Defaults: on-disk file name is the exe's basename; volume is that name
    // with its first letter capitalised (matching the retired xdftool step).
    let name = name.unwrap_or_else(|| {
        Path::new(exe_path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "program".to_owned())
    });
    let volume = volume.unwrap_or_else(|| {
        let mut c = name.chars();
        match c.next() {
            Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
            None => name.clone(),
        }
    });

    let img = match adf_assemble_master(
        &exe,
        &name,
        &volume,
        fs,
        geometry,
        protect,
        title.as_deref(),
    ) {
        Ok(img) => img,
        Err(e) => {
            eprintln!("build198x adf: {e}");
            return ExitCode::from(adf_build_code(&e));
        }
    };

    let mut inputs = vec![exe_path];
    inputs.extend(screen_path);
    if aliases_input(Path::new(out_path), &inputs) {
        eprintln!("build198x adf: {out_path} is one of the inputs; write to another path");
        return ExitCode::from(exit::OUTPUT);
    }
    // Replacing a disk needs --force, as with image and tape outputs.
    if !force && Path::new(out_path).symlink_metadata().is_ok() {
        eprintln!(
            "build198x adf: {} exists (pass --force to replace it)",
            Path::new(out_path).display()
        );
        return ExitCode::from(exit::OUTPUT);
    }
    if let Err(e) = write_atomic(Path::new(out_path), &img) {
        eprintln!("build198x adf: {e}");
        return ExitCode::from(exit::OUTPUT);
    }

    let mut line = match fmt {
        AdfFormat::Text => adf_master_text(out_path, img.len(), &volume, &name, fs, exe.len()),
        AdfFormat::Json => adf_master_json(out_path, img.len(), &volume, &name, fs, exe.len()),
    };
    if let Some(title) = title {
        let (file, len) = (adf_title_name(&name), title.len());
        match fmt {
            AdfFormat::Text => line.push_str(&format!(", after {file} ({len} bytes)")),
            AdfFormat::Json => {
                line.pop();
                line.push_str(&format!(
                    ",\"screen_file\":\"{file}\",\"screen_bytes\":{len}}}"
                ));
            }
        }
    }
    println!("{line}");
    ExitCode::SUCCESS
}

/// The exit code for a disk that can't be built. AmigaDOS refusing a name or
/// path the arguments gave is a usage error; anything else, such as a full
/// disk, means the output can't be built.
fn adf_build_code(e: &adf::Error) -> u8 {
    match e {
        adf::Error::InvalidName { .. } | adf::Error::BadPath { .. } => exit::USAGE,
        _ => exit::BUILD,
    }
}

/// The exit code for a disk that can't be read from. A path that isn't on
/// it leaves the disk sound, so the output can't be built; anything else
/// means the disk itself can't be read.
fn adf_read_code(e: &adf::Error) -> u8 {
    match e {
        adf::Error::NotFound { .. } | adf::Error::BadPath { .. } => exit::BUILD,
        _ => exit::INPUT,
    }
}

/// What the loading screen's program is called on the disk: `title`, unless
/// that is the main program's name. AmigaDOS ignores case.
fn adf_title_name(name: &str) -> &'static str {
    if name.eq_ignore_ascii_case("title") {
        "picture"
    } else {
        "title"
    }
}

fn adf_assemble_master(
    exe: &[u8],
    name: &str,
    label: &str,
    fs: adf::FileSystem,
    geometry: adf::Geometry,
    protect: u32,
    title: Option<&[u8]>,
) -> Result<Vec<u8>, adf::Error> {
    let mut volume = adf::Volume::new(label, fs);
    volume.set_geometry(geometry);
    let mut startup = format!("{name}\n");
    if let Some(title) = title {
        let file = adf_title_name(name);
        startup.insert_str(0, &format!("{file}\n"));
        volume.add_file("s/startup-sequence", startup.as_bytes())?;
        volume.add_file(file, title)?;
    } else {
        volume.add_file("s/startup-sequence", startup.as_bytes())?;
    }
    volume.add_file_with_protection(name, exe, protect)?;
    volume.set_bootable(true);
    volume.build()
}

fn adf_master_text(
    out_path: &str,
    img_len: usize,
    volume: &str,
    name: &str,
    fs: adf::FileSystem,
    exe_len: usize,
) -> String {
    format!(
        "{out_path}: {}K {} disk \"{volume}\", {name} ({exe_len} bytes)",
        img_len / 1024,
        fs.name().to_uppercase(),
    )
}

fn adf_master_json(
    out_path: &str,
    img_len: usize,
    volume: &str,
    name: &str,
    fs: adf::FileSystem,
    exe_len: usize,
) -> String {
    format!(
        "{{\"tool\":\"adf\",\"output\":\"{}\",\"volume\":\"{}\",\"file\":\"{}\",\"filesystem\":\"{}\",\"bytes\":{},\"exe_bytes\":{}}}",
        json_escape(out_path),
        json_escape(volume),
        json_escape(name),
        fs.name(),
        img_len,
        exe_len
    )
}

fn adf_verify(args: &[String]) -> ExitCode {
    let (fmt, rest) = match adf_take_format(args) {
        Ok(v) => v,
        Err(e) => return adf_verb_arg_error("verify", &e),
    };
    let path = match adf_single_disk_arg("verify", &rest) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let img = match adf_read_disk(&path) {
        Ok(b) => b,
        Err(code) => return code,
    };
    adf_run_verify(&img, &path, fmt)
}

/// Open and deep-verify an in-memory image, printing the verdict. Split from
/// `adf_verify` so the open/verify/error paths are testable without a file.
fn adf_run_verify(img: &[u8], path: &str, fmt: AdfFormat) -> ExitCode {
    let disk = match adf::Disk::open(img) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("build198x adf: {e}");
            return ExitCode::from(exit::CHECK_FAILED);
        }
    };
    if let Err(e) = disk.verify() {
        eprintln!("build198x adf: {e}");
        return ExitCode::from(exit::CHECK_FAILED);
    }
    let line = match fmt {
        AdfFormat::Text => adf_verify_text(path, img.len(), disk.filesystem(), &disk.label()),
        AdfFormat::Json => adf_verify_json(path, disk.filesystem(), &disk.label()),
    };
    println!("{line}");
    ExitCode::SUCCESS
}

fn adf_verify_text(path: &str, img_len: usize, fs: adf::FileSystem, label: &str) -> String {
    format!(
        "{path}: OK — {}K {} \"{label}\"",
        img_len / 1024,
        fs.name().to_uppercase(),
    )
}

fn adf_verify_json(path: &str, fs: adf::FileSystem, label: &str) -> String {
    format!(
        "{{\"tool\":\"adf\",\"command\":\"verify\",\"input\":\"{}\",\"filesystem\":\"{}\",\"label\":\"{}\",\"result\":\"ok\"}}",
        json_escape(path),
        fs.name(),
        json_escape(label)
    )
}

fn adf_info(args: &[String]) -> ExitCode {
    let (fmt, rest) = match adf_take_format(args) {
        Ok(v) => v,
        Err(e) => return adf_verb_arg_error("info", &e),
    };
    let recursive = rest.iter().any(|arg| arg == "--recursive");
    let rest: Vec<String> = rest
        .into_iter()
        .filter(|arg| arg != "--recursive")
        .collect();
    let path = match adf_single_disk_arg("info", &rest) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let img = match adf_read_disk(&path) {
        Ok(b) => b,
        Err(code) => return code,
    };
    adf_run_info(&img, &path, fmt, recursive)
}

/// Open an in-memory image and print its label, filesystem, and root listing.
fn adf_run_info(img: &[u8], path: &str, fmt: AdfFormat, recursive: bool) -> ExitCode {
    let disk = match adf::Disk::open(img) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("build198x adf: {e}");
            return ExitCode::from(exit::INPUT);
        }
    };
    let entries = match if recursive {
        adf_recursive_entries(&disk)
    } else {
        disk.list("")
            .map(adf_sorted_entries)
            .map_err(|e| e.to_string())
    } {
        Ok(e) => e,
        Err(e) => {
            eprintln!("build198x adf: {e}");
            return ExitCode::from(exit::INPUT);
        }
    };
    let line = match fmt {
        AdfFormat::Text => {
            adf_info_text(path, img.len(), disk.filesystem(), &disk.label(), &entries)
        }
        AdfFormat::Json => adf_info_json(
            path,
            img.len(),
            disk.filesystem(),
            &disk.label(),
            &entries,
            recursive,
        ),
    };
    println!("{line}");
    ExitCode::SUCCESS
}

/// Entries sorted by name — the stable order `info` presents.
fn adf_sorted_entries(mut entries: Vec<adf::Entry>) -> Vec<adf::Entry> {
    entries.sort_by(|a, b| adf_amiga_name_cmp(&a.name, &b.name));
    entries
}

fn adf_amiga_name_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.bytes()
        .map(|byte| byte.to_ascii_lowercase())
        .cmp(b.bytes().map(|byte| byte.to_ascii_lowercase()))
        .then_with(|| a.cmp(b))
}

fn adf_recursive_entries(disk: &adf::Disk<'_>) -> Result<Vec<adf::Entry>, String> {
    let mut entries = Vec::new();
    let mut seen_dirs = std::collections::BTreeSet::new();
    seen_dirs.insert(
        disk.volume_provenance()
            .map_err(|e| e.to_string())?
            .root_block,
    );
    adf_walk_directory(disk, "", &mut seen_dirs, &mut entries)?;
    Ok(entries)
}

fn adf_walk_directory(
    disk: &adf::Disk<'_>,
    parent: &str,
    seen_dirs: &mut std::collections::BTreeSet<u32>,
    out: &mut Vec<adf::Entry>,
) -> Result<(), String> {
    for entry in adf_sorted_entries(disk.list(parent).map_err(|e| e.to_string())?) {
        let path = if parent.is_empty() {
            entry.name.clone()
        } else {
            format!("{parent}/{}", entry.name)
        };
        out.push(adf::Entry {
            name: path.clone(),
            kind: entry.kind,
            size: entry.size,
        });
        if entry.kind == adf::EntryKind::Directory {
            let evidence = disk.inspect(&path).map_err(|e| e.to_string())?;
            let header = evidence
                .components
                .last()
                .ok_or_else(|| format!("{path}: missing directory provenance"))?
                .header_block;
            if !seen_dirs.insert(header) {
                return Err(format!(
                    "directory block {header} is reached more than once at {path:?}"
                ));
            }
            adf_walk_directory(disk, &path, seen_dirs, out)?;
        }
    }
    Ok(())
}

fn adf_info_text(
    path: &str,
    img_len: usize,
    fs: adf::FileSystem,
    label: &str,
    entries: &[adf::Entry],
) -> String {
    let mut out = format!(
        "{path}: {}K {} \"{label}\"",
        img_len / 1024,
        fs.name().to_uppercase(),
    );
    if entries.is_empty() {
        out.push_str("\n  (empty)");
        return out;
    }
    let rows: Vec<(&str, &str, String)> = entries
        .iter()
        .map(|e| {
            let (kind, size) = match e.kind {
                adf::EntryKind::File => ("file", e.size.to_string()),
                adf::EntryKind::Directory => ("dir", "-".to_owned()),
            };
            (e.name.as_str(), kind, size)
        })
        .collect();
    let name_w = rows
        .iter()
        .map(|(n, ..)| n.chars().count())
        .chain(std::iter::once(4))
        .max()
        .unwrap_or(4);
    let size_w = rows
        .iter()
        .map(|(.., s)| s.len())
        .chain(std::iter::once(4))
        .max()
        .unwrap_or(4);
    out.push_str(&format!(
        "\n  {:<name_w$}  {:<4}  {:>size_w$}",
        "NAME", "KIND", "SIZE"
    ));
    for (name, kind, size) in &rows {
        out.push_str(&format!("\n  {name:<name_w$}  {kind:<4}  {size:>size_w$}"));
    }
    out
}

fn adf_info_json(
    path: &str,
    img_len: usize,
    fs: adf::FileSystem,
    label: &str,
    entries: &[adf::Entry],
    recursive: bool,
) -> String {
    let mut out = format!(
        "{{\"tool\":\"adf\",\"command\":\"info\",\"input\":\"{}\",\"filesystem\":\"{}\",\"label\":\"{}\",\"bytes\":{},\"entries\":[",
        json_escape(path),
        fs.name(),
        json_escape(label),
        img_len
    );
    for (i, e) in entries.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let kind = match e.kind {
            adf::EntryKind::File => "file",
            adf::EntryKind::Directory => "dir",
        };
        let name_key = if recursive { "path" } else { "name" };
        out.push_str(&format!(
            "{{\"{name_key}\":\"{}\",\"kind\":\"{}\",\"size\":{}}}",
            json_escape(&e.name),
            kind,
            e.size
        ));
    }
    out.push_str("]}");
    out
}

// --- create: the general Volume builder ---

/// `build198x adf extract <disk.adf> <amiga-path> -o <host-path> [--force]` — copy one file's
/// exact bytes out of an ADF. The source image is only ever read.
fn adf_extract(args: &[String]) -> ExitCode {
    let (fmt, rest) = match adf_take_format(args) {
        Ok(v) => v,
        Err(e) => return adf_verb_arg_error("extract", &e),
    };

    let mut positional: Vec<&String> = Vec::new();
    let mut out_path: Option<&String> = None;
    let mut force = false;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--help" | "-h" => {
                println!("{}\n\n{}", adf_verb_usage("extract"), exit::POINTER);
                return ExitCode::SUCCESS;
            }
            "--force" => force = true,
            "-o" | "--output" => {
                i += 1;
                match rest.get(i) {
                    Some(v) => out_path = Some(v),
                    None => return adf_verb_arg_error("extract", "-o needs a path"),
                }
            }
            other if other.starts_with('-') => {
                return adf_verb_arg_error("extract", &format!("unknown flag `{other}`"));
            }
            _ => positional.push(&rest[i]),
        }
        i += 1;
    }
    let [disk_path, amiga_path] = positional[..] else {
        return adf_verb_arg_error("extract", "expected <disk.adf> <amiga-path>");
    };
    let Some(out_path) = out_path else {
        return adf_verb_arg_error("extract", "no output path given (-o <host-path>)");
    };

    let img = match adf_read_disk(disk_path) {
        Ok(b) => b,
        Err(code) => return code,
    };
    let out = Path::new(out_path);
    if let Err(e) = adf_check_extract_destination(Path::new(disk_path), out, force) {
        eprintln!("build198x adf: {e}");
        return ExitCode::from(exit::OUTPUT);
    }
    let extracted = match adf_extract_file(&img, amiga_path) {
        Ok(x) => x,
        Err((code, e)) => {
            eprintln!("build198x adf: {disk_path}: {e}");
            return ExitCode::from(code);
        }
    };
    if let Err(e) = write_atomic(out, &extracted.bytes) {
        eprintln!("build198x adf: {e}");
        return ExitCode::from(exit::OUTPUT);
    }

    let line = match fmt {
        AdfFormat::Text => format!(
            "{out_path}: {} from {disk_path}:{} ({})",
            adf_plural(extracted.bytes.len(), "byte"),
            extracted.resolved,
            extracted.fs.name().to_uppercase(),
        ),
        AdfFormat::Json => format!(
            "{{\"tool\":\"adf\",\"command\":\"extract\",\"input\":\"{}\",\"path\":\"{}\",\"resolved\":\"{}\",\"output\":\"{}\",\"filesystem\":\"{}\",\"bytes\":{}}}",
            json_escape(disk_path),
            json_escape(amiga_path),
            json_escape(&extracted.resolved),
            json_escape(out_path),
            extracted.fs.name(),
            extracted.bytes.len(),
        ),
    };
    println!("{line}");
    ExitCode::SUCCESS
}

/// One file read out of a disk, with the spelling AmigaDOS resolved it to.
struct AdfExtracted {
    resolved: String,
    fs: adf::FileSystem,
    bytes: Vec<u8>,
}

/// Resolve `amiga_path` on the disk the way AmigaDOS does (case-insensitively)
/// and read the file it names. Directories, the root, and anything the
/// library reports as missing or corrupt are errors.
fn adf_extract_file(img: &[u8], amiga_path: &str) -> Result<AdfExtracted, (u8, String)> {
    let failed = |e: adf::Error| (adf_read_code(&e), e.to_string());
    let disk = adf::Disk::open(img).map_err(failed)?;
    let provenance = disk.inspect(amiga_path).map_err(failed)?;
    if provenance.file.is_none() {
        return Err((
            exit::BUILD,
            format!("`{amiga_path}` is a directory, not a file"),
        ));
    }
    let resolved = provenance
        .components
        .iter()
        .map(|c| c.stored_name.as_str())
        .collect::<Vec<_>>()
        .join("/");
    let bytes = disk.read(amiga_path).map_err(failed)?;
    Ok(AdfExtracted {
        resolved,
        fs: disk.filesystem(),
        bytes,
    })
}

/// Refuse to replace an existing file unless `--force` was given, and never
/// write over the disk being read, even with it.
fn adf_check_extract_destination(disk: &Path, out: &Path, force: bool) -> Result<(), String> {
    if !out.exists() {
        return Ok(());
    }
    if out.is_dir() {
        return Err(format!("{} is a directory", out.display()));
    }
    let same = match (disk.canonicalize(), out.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if same {
        return Err(format!(
            "{} is the disk being read; extract to another path",
            out.display()
        ));
    }
    if !force {
        return Err(format!(
            "{} already exists; pass --force to replace it",
            out.display()
        ));
    }
    Ok(())
}

fn adf_create(args: &[String]) -> ExitCode {
    let (fmt, rest) = match adf_take_format(args) {
        Ok(v) => v,
        Err(e) => return adf_verb_arg_error("create", &e),
    };

    let mut out_path: Option<String> = None;
    let mut label: Option<String> = None;
    let mut adds: Vec<(String, String)> = Vec::new();
    let mut protections: Vec<(String, u32)> = Vec::new();
    let mut mkdirs: Vec<String> = Vec::new();
    let mut bootable = false;
    let mut startup: Option<String> = None;
    let mut fs = adf::FileSystem::Ofs;
    let mut force = false;
    let mut geometry = adf::DD;

    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--help" | "-h" => {
                println!("{}\n\n{}", adf_verb_usage("create"), exit::POINTER);
                return ExitCode::SUCCESS;
            }
            "--ffs" => fs = adf::FileSystem::Ffs,
            "--ofs" => fs = adf::FileSystem::Ofs,
            "--dd" => geometry = adf::DD,
            "--hd" => geometry = adf::HD,
            "--force" => force = true,
            "--bootable" => bootable = true,
            "--label" => {
                i += 1;
                match rest.get(i) {
                    Some(v) => label = Some(v.clone()),
                    None => return adf_verb_arg_error("create", "--label needs a value"),
                }
            }
            "--startup" => {
                i += 1;
                match rest.get(i) {
                    Some(v) => startup = Some(v.clone()),
                    None => return adf_verb_arg_error("create", "--startup needs a command"),
                }
            }
            "--mkdir" => {
                i += 1;
                match rest.get(i) {
                    Some(v) => mkdirs.push(v.clone()),
                    None => return adf_verb_arg_error("create", "--mkdir needs a path"),
                }
            }
            "--add" => {
                i += 1;
                match rest.get(i) {
                    Some(v) => match parse_amiga_add(v) {
                        Ok(pair) => adds.push(pair),
                        Err(e) => return adf_verb_arg_error("create", &e),
                    },
                    None => return adf_verb_arg_error("create", "--add needs a host file"),
                }
            }
            "--protect-file" => {
                i += 1;
                match rest.get(i) {
                    Some(v) => match adf_parse_file_protection(v) {
                        Ok(rule) => protections.push(rule),
                        Err(e) => return adf_verb_arg_error("create", &e),
                    },
                    None => {
                        return adf_verb_arg_error(
                            "create",
                            "--protect-file needs <dest>=<RWED letters>",
                        );
                    }
                }
            }
            other if other.starts_with('-') => {
                return adf_verb_arg_error("create", &format!("unknown flag `{other}`"));
            }
            _ => {
                if out_path.is_some() {
                    return adf_verb_arg_error("create", "more than one output path given");
                }
                out_path = Some(rest[i].clone());
            }
        }
        i += 1;
    }

    let Some(out_path) = out_path else {
        return adf_verb_arg_error("create", "no output path given (<out.adf>)");
    };
    let label = label.unwrap_or_else(|| default_amiga_label(&out_path));
    if let Err(e) = adf_validate_protections(&adds, &protections) {
        return adf_verb_arg_error("create", &e);
    }
    if startup.is_some() {
        bootable = true; // a startup-sequence only runs on a bootable disk
    }

    let img = match adf_build_volume(
        &label,
        fs,
        geometry,
        bootable,
        &mkdirs,
        &adds,
        &protections,
        startup.as_deref(),
    ) {
        Ok(img) => img,
        Err(code) => return code,
    };

    let hosts: Vec<&str> = adds.iter().map(|(host, _)| host.as_str()).collect();
    if aliases_input(Path::new(&out_path), &hosts) {
        eprintln!("build198x adf: {out_path} is a file being added; write to another path");
        return ExitCode::from(exit::OUTPUT);
    }
    // Replacing a disk needs --force, as with image and tape outputs.
    if !force && Path::new(&out_path).symlink_metadata().is_ok() {
        eprintln!(
            "build198x adf: {} exists (pass --force to replace it)",
            Path::new(&out_path).display()
        );
        return ExitCode::from(exit::OUTPUT);
    }
    if let Err(e) = write_atomic(Path::new(&out_path), &img) {
        eprintln!("build198x adf: {e}");
        return ExitCode::from(exit::OUTPUT);
    }

    let files = adds.len() + usize::from(startup.is_some());
    let dirs = mkdirs.len();
    let line = match fmt {
        AdfFormat::Text => adf_create_text(&out_path, img.len(), fs, &label, bootable, files, dirs),
        AdfFormat::Json => adf_create_json(&out_path, img.len(), fs, &label, bootable, files, dirs),
    };
    println!("{line}");
    ExitCode::SUCCESS
}

/// Parse an `--add` spec `host[=dest]`. Without `=`, the destination is the host
/// basename at the root; a `dest` ending in `/` keeps the basename inside it.
/// Split on the first `=` so Windows drive-letter host paths survive.
fn parse_amiga_add(spec: &str) -> Result<(String, String), String> {
    match spec.split_once('=') {
        Some((host, dest)) => {
            if host.is_empty() {
                return Err(format!("--add {spec}: empty host path"));
            }
            if dest.is_empty() {
                return Err(format!("--add {spec}: empty destination"));
            }
            let dest = match dest.strip_suffix('/') {
                Some(dir) => {
                    let base = adf_host_basename(host);
                    if dir.is_empty() {
                        base
                    } else {
                        format!("{dir}/{base}")
                    }
                }
                None => dest.to_owned(),
            };
            Ok((host.to_owned(), dest))
        }
        None => Ok((spec.to_owned(), adf_host_basename(spec))),
    }
}

fn adf_parse_protection(spec: &str) -> Result<u32, String> {
    let mut granted = 0u32;
    for letter in spec.chars() {
        let bit = match letter.to_ascii_lowercase() {
            'r' => 3,
            'w' => 2,
            'e' => 1,
            'd' => 0,
            other => return Err(format!("invalid protection letter `{other}` (use rwed)")),
        };
        let mask = 1 << bit;
        if granted & mask != 0 {
            return Err(format!("duplicate protection letter `{letter}`"));
        }
        granted |= mask;
    }
    Ok(!granted & 0x0f)
}

fn adf_parse_file_protection(spec: &str) -> Result<(String, u32), String> {
    let Some((path, letters)) = spec.split_once('=') else {
        return Err(format!(
            "--protect-file {spec}: expected <dest>=<RWED letters>"
        ));
    };
    if path.is_empty() {
        return Err(format!("--protect-file {spec}: empty destination"));
    }
    Ok((path.to_owned(), adf_parse_protection(letters)?))
}

fn adf_validate_protections(
    adds: &[(String, String)],
    protections: &[(String, u32)],
) -> Result<(), String> {
    for (index, (path, _)) in protections.iter().enumerate() {
        if protections[..index]
            .iter()
            .any(|(previous, _)| previous == path)
        {
            return Err(format!("protection for `{path}` was given more than once"));
        }
        if !adds.iter().any(|(_, dest)| dest == path) {
            return Err(format!(
                "--protect-file names `{path}`, but no --add writes that destination"
            ));
        }
    }
    Ok(())
}

fn adf_host_basename(host: &str) -> String {
    Path::new(host)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| host.to_owned())
}

fn default_amiga_label(out_path: &str) -> String {
    let stem = Path::new(out_path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut c = stem.chars();
    match c.next() {
        Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
        None => "Disk".to_owned(),
    }
}

/// Read each host file and assemble the volume; any failure maps to `exit 1`.
#[allow(clippy::too_many_arguments)] // One parameter per `adf create` option.
fn adf_build_volume(
    label: &str,
    fs: adf::FileSystem,
    geometry: adf::Geometry,
    bootable: bool,
    mkdirs: &[String],
    adds: &[(String, String)],
    protections: &[(String, u32)],
    startup: Option<&str>,
) -> Result<Vec<u8>, ExitCode> {
    let mut files = Vec::with_capacity(adds.len());
    for (host, dest) in adds {
        match std::fs::read(host) {
            Ok(bytes) => files.push((dest.clone(), bytes)),
            Err(e) => {
                eprintln!("build198x adf: cannot read {host}: {e}");
                return Err(ExitCode::from(exit::INPUT));
            }
        }
    }
    match adf_assemble_volume(
        label,
        fs,
        geometry,
        bootable,
        mkdirs,
        &files,
        protections,
        startup,
    ) {
        Ok(img) => Ok(img),
        Err(e) => {
            eprintln!("build198x adf: {e}");
            Err(ExitCode::from(adf_build_code(&e)))
        }
    }
}

/// Build an ADF image from in-memory contents — pure over the library `Volume`,
/// so it is unit-testable without touching the disk.
#[allow(clippy::too_many_arguments)] // One parameter per `adf create` option.
fn adf_assemble_volume(
    label: &str,
    fs: adf::FileSystem,
    geometry: adf::Geometry,
    bootable: bool,
    mkdirs: &[String],
    files: &[(String, Vec<u8>)],
    protections: &[(String, u32)],
    startup: Option<&str>,
) -> Result<Vec<u8>, adf::Error> {
    let mut vol = adf::Volume::new(label, fs);
    vol.set_geometry(geometry);
    vol.set_bootable(bootable);
    for d in mkdirs {
        vol.add_dir(d)?;
    }
    for (dest, bytes) in files {
        let protect = protections
            .iter()
            .rev()
            .find_map(|(path, bits)| (path == dest).then_some(*bits))
            .unwrap_or(0);
        vol.add_file_with_protection(dest, bytes, protect)?;
    }
    if let Some(cmd) = startup {
        vol.add_file("s/startup-sequence", format!("{cmd}\n").as_bytes())?;
    }
    vol.build()
}

fn adf_create_text(
    out_path: &str,
    img_len: usize,
    fs: adf::FileSystem,
    label: &str,
    bootable: bool,
    files: usize,
    dirs: usize,
) -> String {
    let boot = if bootable { ", bootable" } else { "" };
    format!(
        "{out_path}: created — {}K {} \"{label}\", {}, {}{boot}",
        img_len / 1024,
        fs.name().to_uppercase(),
        adf_plural(files, "file"),
        adf_plural(dirs, "dir"),
    )
}

fn adf_create_json(
    out_path: &str,
    img_len: usize,
    fs: adf::FileSystem,
    label: &str,
    bootable: bool,
    files: usize,
    dirs: usize,
) -> String {
    format!(
        "{{\"tool\":\"adf\",\"command\":\"create\",\"output\":\"{}\",\"filesystem\":\"{}\",\"label\":\"{}\",\"bootable\":{},\"files\":{},\"dirs\":{},\"bytes\":{}}}",
        json_escape(out_path),
        fs.name(),
        json_escape(label),
        bootable,
        files,
        dirs,
        img_len
    )
}

/// `1 file` / `3 files` — singular for one, plural otherwise.
fn adf_plural(n: usize, word: &str) -> String {
    if n == 1 {
        format!("1 {word}")
    } else {
        format!("{n} {word}s")
    }
}

/// Read a disk file, reporting a read failure as `exit 1` with a diagnostic.
fn adf_read_disk(path: &str) -> Result<Vec<u8>, ExitCode> {
    match std::fs::read(path) {
        Ok(b) => Ok(b),
        Err(e) => {
            eprintln!("build198x adf: cannot read {path}: {e}");
            Err(ExitCode::from(exit::INPUT))
        }
    }
}

/// Parse a read verb's single `<disk.adf>` positional (plus `-h`/`--help`).
fn adf_single_disk_arg(verb: &str, rest: &[String]) -> Result<String, ExitCode> {
    let mut path: Option<&String> = None;
    for a in rest {
        match a.as_str() {
            "--help" | "-h" => {
                println!("{}\n\n{}", adf_verb_usage(verb), exit::POINTER);
                return Err(ExitCode::SUCCESS);
            }
            other if other.starts_with('-') => {
                return Err(adf_verb_arg_error(verb, &format!("unknown flag `{other}`")));
            }
            _ => {
                if path.is_some() {
                    return Err(adf_verb_arg_error(verb, "more than one .adf given"));
                }
                path = Some(a);
            }
        }
    }
    match path {
        Some(p) => Ok(p.clone()),
        None => Err(adf_verb_arg_error(verb, "no .adf given")),
    }
}

fn adf_verb_arg_error(verb: &str, msg: &str) -> ExitCode {
    eprintln!("build198x adf {verb}: {msg}\n\n{}", adf_verb_usage(verb));
    ExitCode::from(exit::USAGE)
}

fn adf_arg_error(msg: &str) -> ExitCode {
    eprintln!("build198x adf: {msg}\n\n{}", adf_master_usage());
    ExitCode::from(exit::USAGE)
}

fn adf_usage() -> String {
    let name = env!("CARGO_PKG_NAME");
    format!(
        "{name} adf — master, create, verify, and inspect bootable Amiga ADF floppies\n\n\
         usage:\n\
         \x20 {name} adf <exe> -o <out.adf> [flags]         master (shorthand)\n\
         \x20 {name} adf master <exe> -o <out.adf> [flags]  master a hunk exe into a bootable disk\n\
         \x20 {name} adf create <out.adf> [flags]           build a volume from files and dirs\n\
         \x20 {name} adf verify <disk.adf>                  check an ADF's integrity\n\
         \x20 {name} adf info <disk.adf>                     show label, filesystem, and contents\n\
         \x20 {name} adf extract <disk.adf> <path> -o <out>  copy one file's bytes out of a disk\n\n\
         Every verb takes --format text|json (default text). Run\n\
         `{name} adf <verb> --help` for a verb's own options."
    )
}

fn adf_master_usage() -> String {
    format!(
        "{name} adf master — master a hunk executable into a bootable Amiga floppy\n\n\
         usage:\n\
         \x20 {name} adf [master] <exe> -o <out.adf> [--screen <picture.iff>] [--volume <label>] [--name <file>] [--ffs] [--hd] [--force]\n\n\
         Writes an `.adf` that boots straight into the program. OFS is the\n\
         default (boots on a bare A500/KS1.3); --ffs is denser but needs\n\
         KS2.0+. The disk is an 880K DD floppy unless --hd asks for a 1760K\n\
         one, which needs an HD drive. Deterministic (zeroed dates) — byte-stable output.\n\n\
         options:\n\
         \x20 -o, --output <path>   the .adf to write (required)\n\
         \x20 --screen <picture>    an IFF ILBM to show while the program loads, 320 or 640\n\
         \x20                       wide; it stays up until the program shows its own display,\n\
         \x20                       and keeps its chip memory (50K for 320x256 in 32 colours)\n\
         \x20 --volume <label>      disk label (default: capitalised file name)\n\
         \x20 --name <file>         on-disk file + startup-sequence command\n\
         \x20                       (default: the executable's basename)\n\
         \x20 --protect <rwed>      executable permissions (default: rwed)\n\
         \x20 --ofs | --ffs         filesystem (default: --ofs; --ffs needs KS2.0+)\n\
         \x20 --dd | --hd           density (default: --dd, 880K; --hd is 1760K, needs an HD drive)\n\
         \x20 --force               replace an existing disk (refused without it)\n\
         \x20 --format <fmt>        output format: text (default) or json",
        name = env!("CARGO_PKG_NAME")
    )
}

fn adf_verb_usage(verb: &str) -> String {
    let name = env!("CARGO_PKG_NAME");
    match verb {
        "create" => format!(
            "{name} adf create — build an ADF volume from files and directories\n\n\
             usage:\n\
             \x20 {name} adf create <out.adf> [options]\n\n\
             options:\n\
             \x20 --label <name>        volume label (default: capitalised output stem)\n\
             \x20 --add <host>[=<dest>] add a host file at <dest> (repeatable; dest\n\
             \x20                       defaults to the basename; a trailing / keeps it)\n\
             \x20 --protect-file <dest>=<rwed>  set one added file's permissions\n\
             \x20 --mkdir <dest>        create an empty directory (repeatable)\n\
             \x20 --bootable           write a boot block (default: not bootable)\n\
             \x20 --startup <cmd>      write s/startup-sequence running <cmd> (implies --bootable)\n\
             \x20 --ofs | --ffs        filesystem (default: --ofs; --ffs needs KS2.0+)\n\
             \x20 --dd | --hd          density (default: --dd, 880K; --hd is 1760K, needs an HD drive)\n\
             \x20 --force              replace an existing disk (refused without it)\n\
             \x20 --format <fmt>       output format: text (default) or json"
        ),
        "verify" => format!(
            "{name} adf verify — check an ADF's integrity (checksums + structure)\n\n\
             usage:\n\
             \x20 {name} adf verify <disk.adf> [--format text|json]\n\n\
             Exits 0 if the disk is sound, 1 if it is damaged or not an ADF,\n\
             and 3 if the file can't be read."
        ),
        "extract" => format!(
            "{name} adf extract — copy one file's exact bytes out of an ADF\n\n\
             usage:\n\
             \x20 {name} adf extract <disk.adf> <amiga-path> -o <host-path> [--force]\n\n\
             <amiga-path> is slash-separated and matched as AmigaDOS matches names,\n\
             ignoring case. The disk is only read. An existing <host-path> is kept\n\
             unless --force is given, and is replaced atomically when it is.\n\n\
             options:\n\
             \x20 -o, --output <path>   the host file to write (required)\n\
             \x20 --force              replace an existing host file\n\
             \x20 --format <fmt>       output format: text (default) or json"
        ),
        "info" => format!(
            "{name} adf info — show an ADF's label, filesystem, and root listing\n\n\
             usage:\n\
             \x20 {name} adf info <disk.adf> [--format text|json]"
        ),
        _ => adf_master_usage(),
    }
}

// --- basic: a BASIC listing to the file its machine loads ---

/// A `--bank` value: which bank, where its block goes and the file it is in.
struct BankArg<'a> {
    number: u8,
    address: u16,
    path: &'a str,
}

/// Read `<n>=<file>` or `<n>=<file>@<address>`. A file whose own name ends in
/// `@` and digits needs its address given too.
fn bank_arg(value: &str) -> Result<BankArg<'_>, String> {
    let bad = || format!("--bank `{value}` is not <bank>=<file>[@address]");
    let (number, rest) = value.split_once('=').ok_or_else(bad)?;
    let number = number.parse().map_err(|_| bad())?;
    let (path, address) = match rest.rsplit_once('@') {
        Some((path, digits))
            if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) =>
        {
            let address = digits
                .parse()
                .map_err(|_| format!("--bank address {digits} is not 49152..65535"))?;
            (path, address)
        }
        _ => (rest, build198x::spectrum_banks::BANK_START),
    };
    if path.is_empty() {
        return Err(bad());
    }
    Ok(BankArg {
        number,
        address,
        path,
    })
}

/// Read each bank's file, in the order given.
fn read_banks(banks: &[BankArg<'_>]) -> Result<Vec<Vec<u8>>, String> {
    let read = |bank: &BankArg<'_>| {
        std::fs::read(bank.path).map_err(|e| format!("cannot read {}: {e}", bank.path))
    };
    banks.iter().map(read).collect()
}

/// Pair the banks with their files' bytes.
fn bank_blocks<'a>(
    banks: &[BankArg<'_>],
    bytes: &'a [Vec<u8>],
) -> Vec<build198x::spectrum_banks::Bank<'a>> {
    (banks.iter().zip(bytes))
        .map(|(bank, bytes)| build198x::spectrum_banks::Bank {
            number: bank.number,
            address: bank.address,
            bytes,
        })
        .collect()
}

/// The banks in a report: JSON objects, or text to follow the CODE's.
fn banks_report(banks: &[build198x::spectrum_banks::Bank<'_>], fmt: AdfFormat) -> String {
    let parts = banks.iter().map(|bank| {
        let (number, address, length) = (bank.number, bank.address, bank.bytes.len());
        if fmt == AdfFormat::Json {
            format!("{{\"bank\":{number},\"load_address\":{address},\"length\":{length}}}")
        } else {
            format!("; bank {number}: {length} bytes at {address}")
        }
    });
    let parts: Vec<String> = parts.collect();
    if fmt == AdfFormat::Json {
        format!("[{}]", parts.join(","))
    } else {
        let note = if banks.iter().any(|bank| bank.takes_over()) {
            "; starts with interrupts off"
        } else {
            ""
        };
        format!("{}{note}", parts.concat())
    }
}

const PLUS3_USAGE: &str =
    "build198x plus3 — master a Spectrum +3 disk that the Loader menu option starts

usage:
  build198x plus3 --code <code.bin> --load-address <decimal> -o <out.dsk> [options]
  build198x plus3 --basic <loader.bas> --code <code.bin> --load-address <decimal> -o <out.dsk>

Writes a standard 180 KiB +3 disk. The +3's menu runs the BASIC program called
DISK, which is generated: it sets the colours, CLEARs below the CODE, shows the
loading screen if there is one, loads the CODE and calls the entry.

--basic replaces it with your own listing, used as written. The CODE is then
called DIAG.BIN, your listing must load and call it, and the loader options
below do not apply.

loader options:
  --screen <screen.scr>    6912-byte loading screen (default: none)
  --entry <decimal>        address the program starts at (default: the load
                           address)
  --name <name>            names the CODE's file: its first eight letters and
                           digits, then .BIN (default: the output file's stem)
  --border|--paper|--ink <0-7>   the loader's colours (default: 0)
  --bank <n>=<file>[@address]    also fill one of the 128K's RAM banks: 0, 1, 3, 4,
                           6 or 7. The file loads at 49152 unless you give an
                           address. Repeat it for each bank.

The program starts with bank 0 in view and paging on. Bank 7 past the second
screen (56064 and up) is +3DOS's workspace. If --bank 7 fills any of it, the
program starts with interrupts off and can't use the disk system afterwards.
If bank 0 uses the same addresses, bank 7 is read without +3DOS: a red border
means a sector can't be read and is being tried again.

options:
  --format text|json       report format (default: text)
  --force                  replace an existing output file

exit codes: the same for every command; see `build198x --help`";

fn plus3_command(args: &[String]) -> ExitCode {
    match plus3_run(args) {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err((message, code)) => {
            eprintln!("build198x plus3: {message}");
            ExitCode::from(code)
        }
    }
}

fn plus3_run(args: &[String]) -> Result<String, (String, u8)> {
    use build198x::plus3::{
        AUTHORED_CODE_FILE, Loader, SCREEN_FILE, build_with_banks, code_file_name,
    };
    let usage = |message: String| (message, exit::USAGE);
    let (fmt, args) = adf_take_format(args).map_err(usage)?;
    let (mut basic, mut code, mut output, mut load) = (None, None, None, None);
    let (mut screen, mut entry, mut name) = (None, None, None);
    let (mut border, mut paper, mut ink) = (None, None, None);
    let mut banks = Vec::new();
    let mut force = false;
    let mut args = args.iter().map(String::as_str);
    while let Some(flag) = args.next() {
        let target = match flag {
            "--help" | "-h" => return Ok(PLUS3_USAGE.to_owned()),
            "--force" => {
                force = true;
                continue;
            }
            "--bank" => {
                let value = args
                    .next()
                    .ok_or_else(|| usage("--bank needs a value".to_owned()))?;
                banks.push(bank_arg(value).map_err(usage)?);
                continue;
            }
            "--basic" => &mut basic,
            "--code" => &mut code,
            "-o" | "--output" => &mut output,
            "--load-address" => &mut load,
            "--screen" => &mut screen,
            "--entry" => &mut entry,
            "--name" => &mut name,
            "--border" => &mut border,
            "--paper" => &mut paper,
            "--ink" => &mut ink,
            other => {
                return Err(usage(format!(
                    "unknown argument `{other}`\n\n{PLUS3_USAGE}"
                )));
            }
        };
        let Some(value) = args.next() else {
            return Err(usage(format!("{flag} needs a value")));
        };
        if target.replace(value).is_some() {
            return Err(usage(format!("{flag} given twice")));
        }
    }
    let (Some(code), Some(output), Some(load)) = (code, output, load) else {
        return Err(usage(format!(
            "--code, --load-address and -o are required\n\n{PLUS3_USAGE}"
        )));
    };
    if basic.is_some() {
        let generated_only = [
            ("--screen", screen),
            ("--entry", entry),
            ("--name", name),
            ("--border", border),
            ("--paper", paper),
            ("--ink", ink),
            ("--bank", banks.first().map(|bank| bank.path)),
        ];
        if let Some((flag, _)) = generated_only.iter().find(|(_, value)| value.is_some()) {
            return Err(usage(format!(
                "{flag} is for the generated loader; with --basic your listing decides"
            )));
        }
    }
    let address = |flag: &str, value: &str| {
        (value.parse::<u16>()).map_err(|_| usage(format!("{flag} must be decimal 0..65535")))
    };
    let load = address("--load-address", load)?;
    let entry = entry.map(|value| address("--entry", value)).transpose()?;
    let colour = |flag: &str, value: Option<&str>| match value {
        None => Ok(0),
        Some(value) => (value.parse::<u8>().ok().filter(|colour| *colour < 8))
            .ok_or_else(|| usage(format!("{flag} must be 0..7"))),
    };
    let (border, paper, ink) = (
        colour("--border", border)?,
        colour("--paper", paper)?,
        colour("--ink", ink)?,
    );
    let out = Path::new(output);
    let inputs: Vec<&str> = ([Some(code), basic, screen].into_iter().flatten())
        .chain(banks.iter().map(|bank| bank.path))
        .collect();
    check_master_output(out, "dsk", &inputs, force)
        .map_err(|(message, code)| (message.to_owned(), code))?;
    let read = |path: &str| {
        std::fs::read(path).map_err(|e| (format!("cannot read {path}: {e}"), exit::INPUT))
    };
    let source = basic
        .map(|path| {
            std::fs::read_to_string(path)
                .map_err(|e| (format!("cannot read {path}: {e}"), exit::INPUT))
        })
        .transpose()?;
    let payload = read(code)?;
    let screen = screen.map(read).transpose()?;
    let stem = out.file_stem().map(|s| s.to_string_lossy().into_owned());
    let generated_name = code_file_name(name.unwrap_or(&stem.unwrap_or_default()));
    let (loader, code_file) = match &source {
        Some(source) => (Loader::Authored(source), AUTHORED_CODE_FILE),
        None => (
            Loader::Generated {
                border,
                paper,
                ink,
                entry,
                screen: screen.as_deref(),
                code_file: &generated_name,
            },
            generated_name.as_str(),
        ),
    };
    let bank_bytes = read_banks(&banks).map_err(|e| (e, exit::INPUT))?;
    let banks = bank_blocks(&banks, &bank_bytes);
    let built = build_with_banks(loader, &payload, load, &banks)
        .map_err(|e| (e.to_string(), basic_error_code(e.kind)))?;
    write_atomic(out, &built.bytes).map_err(|e| (e, exit::OUTPUT))?;
    let banks = banks_report(&banks, fmt);
    Ok(if fmt == AdfFormat::Json {
        let entry = (built.entry).map_or_else(|| "null".to_owned(), |entry| entry.to_string());
        let screen = screen.map_or_else(|| "null".to_owned(), |_| format!("\"{SCREEN_FILE}\""));
        format!(
            "{{\"converter_version\":\"{}\",\"status\":\"ok\",\"output\":\"{}\",\"format\":\"standard-dsk-plus3-180k\",\"bytes\":{},\"basic_file\":\"DISK\",\"code_file\":\"{code_file}\",\"screen_file\":{screen},\"autorun\":{},\"basic_length\":{},\"code_length\":{},\"load_address\":{load},\"entry\":{entry},\"banks\":{banks}}}",
            env!("CARGO_PKG_VERSION"),
            json_escape(output),
            built.bytes.len(),
            built.autorun,
            built.basic_length,
            payload.len(),
        )
    } else {
        let started = (built.entry)
            .map(|entry| format!(", started at {entry}"))
            .unwrap_or_default();
        let shown = if screen.is_some() {
            " a loading screen;"
        } else {
            ""
        };
        format!(
            "{output}: {} bytes; DISK autorun {};{shown} {code_file} {} bytes at {load}{started}{banks}",
            built.bytes.len(),
            built.autorun,
            payload.len(),
        )
    })
}

const TAPE_USAGE: &str = "build198x tape — master a program onto a tape its machine loads

usage:
  build198x tape --machine <id> --code <code.bin> --load-address <decimal> -o <out> [options]

machines:
  sinclair-zx-spectrum   a .tap of BASIC loader, SCREEN$ and CODE
  commodore-c64          a .tap that SHIFT and RUN/STOP load and start
  commodore-vic-20       the same, for the VIC-20
  amstrad-cpc            a .cdt of one machine-code file; RUN\" loads and starts it.
                         With --screen, it shows the screen first
  microsoft-msx1         a .cas or .wav of one machine-code file; BLOAD\"CAS:\",R
                         loads and starts it. With --screen, RUN\"CAS:\" shows the
                         screen, then loads it
  acorn-bbc-micro        a .uef of one machine-code file; *RUN loads and starts it.
                         With --screen, CHAIN \"\" shows the screen, then loads it

On the Spectrum the loader is generated: it sets the colours, CLEARs below the CODE, loads the
screen and the CODE, and calls the entry. --basic replaces it with your own
listing, used as written; the loader options below then do not apply.

On the CPC the program must lie within 64-45311, the RAM the firmware frees.

On the C64 --code can be a .prg, which holds its own load address; leave out
--load-address. The program must lie within 2049-40959 ($0801-$9FFF) or
49152-53247 ($C000-$CFFF). If it loads at 2049 and starts with its own BASIC
line, that starts it; any other gets a small loader. There is no loading
screen, because the C64 blanks the picture while it reads a tape. For a BASIC
listing, use `build198x basic` with -o <out.tap>.

The VIC-20 takes the same options and --ram, the RAM added: none (default), 3k,
8k, 16k or 24k. The program must lie within 4097-7679 ($1001-$1DFF), 1025-7679
($0401-$1DFF) with 3k, or from 4609 ($1201) to 16383, 24575 or 32767 with 8k,
16k or 24k. The tape works only with the RAM it was made for.

On the MSX the program must lie within 32768-61439 ($8000-$EFFF), or from 49152
($C000) on a machine with 16 KB. A .cas is for emulators, and a .wav is sound
to play into a real machine. For a BASIC listing, use `build198x basic`.

On the BBC Micro it must lie within 3584-31743 (&0E00-&7BFF), between the
system's workspace and the MODE 7 screen, or below the loading screen. For a BASIC listing, use
`build198x basic` instead.

options for every machine:
  --entry <decimal>        address the program starts at (default: the load address)
  --name <name>            tape name (default: the output file's stem); on the
                           Spectrum it names the loader block
  --format text|json       report format (default: text)
  --force                  replace an existing output file

Spectrum options:
  --screen <screen.scr>    6912-byte loading screen (default: a test card)
  --basic <loader.bas>     your own loader instead of the generated one
  --model 48k|16k|128k     Spectrum model, which sets the top of RAM (default: 48k)
  --bank <n>=<file>[@address]    also fill one of the 128K's RAM banks: 0, 1, 3, 4,
                           6 or 7. The file loads at 49152 unless you give an
                           address. Repeat it for each bank;
                           needs --model 128k. The program starts with bank 0
                           in view and paging on, and with interrupts off if
                           bank 7's file goes past 56063

  --border|--paper|--ink <0-7>   generated loader colours (default: 0)
  --code-name <name>       CODE block name (default: --name)
  --screen-name <name>     screen block name (default: screen)

BBC Micro options:
  --screen <screen.bin>    loading screen: the mode's screen memory
  --screen-mode <0-7>      the mode it is for; needed with --screen
  --palette <c,c,...>      a colour 0-15 for each of the mode's colours
                           (default: the mode's own)

CPC options:
  --screen <screen.bin>    loading screen: 16384 bytes of screen memory
  --screen-mode <0-2>      the mode it is for; needed with --screen
  --palette <c,c,...>      a colour 0-26 for each of the mode's inks
                           (default: the machine's own)
  --border <0-26>          the border's colour while it loads
                           (default: the machine's own)
  --speed 1000|2000        baud; 2000 halves the wait (default: 1000)

MSX options:
  --screen <screen.sc2>    SCREEN 2 loading screen: 14336 or 16384 bytes of video
                           RAM, or 6144 of shapes and 6144 of colours
  --border <0-15>          the border's colour, with --screen (default: the
                           machine's own)
  --speed 1200|2400        baud, for a .wav only; 2400 halves the wait, but not
                           every tape deck can keep up (default: 1200)";

/// `build198x tape --machine <id>` — master a program onto a tape, with a
/// loader if it has a loading screen.
/// Exit codes follow the shared table ([`exit`]); each build error's kind
/// picks its code.
fn tape_command(args: &[String]) -> ExitCode {
    let fail = |message: &str, code| {
        eprintln!("build198x tape: {message}");
        ExitCode::from(code)
    };
    let (fmt, args) = match adf_take_format(args) {
        Ok(value) => value,
        Err(e) => return fail(&e, exit::USAGE),
    };
    let (mut code, mut load, mut output, mut entry, mut screen, mut basic) =
        (None, None, None, None, None, None);
    let (mut model, mut name, mut code_name, mut screen_name) = (None, None, None, None);
    let (mut machine, mut speed, mut screen_mode, mut palette) = (None, None, None, None);
    let mut ram = None;
    let (mut border, mut paper, mut ink) = (None, None, None);
    let mut banks = Vec::new();
    let mut force = false;
    let mut i = 0;
    while i < args.len() {
        let target = match args[i].as_str() {
            "--help" | "-h" => {
                println!("{TAPE_USAGE}\n\n{}", exit::POINTER);
                return ExitCode::SUCCESS;
            }
            "--force" => {
                force = true;
                i += 1;
                continue;
            }
            "--bank" => {
                let Some(value) = args.get(i + 1) else {
                    return fail("--bank needs a value", exit::USAGE);
                };
                match bank_arg(value) {
                    Ok(bank) => banks.push(bank),
                    Err(message) => return fail(&message, exit::USAGE),
                }
                i += 2;
                continue;
            }
            "--machine" => &mut machine,
            "--code" => &mut code,
            "--load-address" => &mut load,
            "-o" | "--output" => &mut output,
            "--entry" => &mut entry,
            "--screen" => &mut screen,
            "--basic" => &mut basic,
            "--model" => &mut model,
            "--name" => &mut name,
            "--code-name" => &mut code_name,
            "--screen-name" => &mut screen_name,
            "--border" => &mut border,
            "--paper" => &mut paper,
            "--ink" => &mut ink,
            "--speed" => &mut speed,
            "--screen-mode" => &mut screen_mode,
            "--palette" => &mut palette,
            "--ram" => &mut ram,
            other => {
                return fail(
                    &format!("unknown argument `{other}`\n\n{TAPE_USAGE}"),
                    exit::USAGE,
                );
            }
        };
        i += 1;
        let Some(value) = args.get(i) else {
            return fail(&format!("{} needs a value", args[i - 1]), exit::USAGE);
        };
        if target.replace(value.as_str()).is_some() {
            return fail(&format!("{} given twice", args[i - 1]), exit::USAGE);
        }
        i += 1;
    }
    if !banks.is_empty() {
        if machine.is_some_and(|machine| machine != "sinclair-zx-spectrum") {
            return fail("--bank is for the Spectrum", exit::USAGE);
        }
        if basic.is_some() {
            return fail(
                "--bank is for the generated loader; with --basic your listing pages the banks",
                exit::USAGE,
            );
        }
        if model != Some("128k") {
            return fail("--bank needs --model 128k", exit::USAGE);
        }
    }
    if ram.is_some() && machine != Some("commodore-vic-20") {
        return fail("--ram is for the VIC-20", exit::USAGE);
    }
    if let Some(id @ ("commodore-c64" | "commodore-vic-20")) = machine {
        let vic_20 = id == "commodore-vic-20";
        let short = if vic_20 { "VIC-20" } else { "C64" };
        let others = [
            ("--screen", screen),
            ("--basic", basic),
            ("--model", model),
            ("--code-name", code_name),
            ("--screen-name", screen_name),
            ("--border", border),
            ("--paper", paper),
            ("--ink", ink),
            ("--speed", speed),
            ("--screen-mode", screen_mode),
            ("--palette", palette),
        ];
        return match others.iter().find(|(_, given)| given.is_some()) {
            Some(("--screen", _)) => fail(
                if vic_20 {
                    "there is no loading screen for the VIC-20"
                } else {
                    "a C64 tape can't show a loading screen: the machine blanks the picture while it reads a tape"
                },
                exit::USAGE,
            ),
            Some(("--basic", _)) => fail(
                &format!("for a {short} listing, use `build198x basic` with -o <out.tap>"),
                exit::USAGE,
            ),
            Some((flag, _)) => fail(&format!("{flag} is not for the {short}"), exit::USAGE),
            None => match commodore_tape(
                vic_20.then_some(ram),
                code,
                load,
                entry,
                output,
                name,
                force,
                fmt,
            ) {
                Ok(report) => {
                    println!("{report}");
                    ExitCode::SUCCESS
                }
                Err((message, code)) => fail(&message, code),
            },
        };
    }
    if machine == Some("microsoft-msx1") {
        let others = [
            ("--basic", basic),
            ("--model", model),
            ("--code-name", code_name),
            ("--screen-name", screen_name),
            ("--paper", paper),
            ("--ink", ink),
            ("--screen-mode", screen_mode),
            ("--palette", palette),
        ];
        return match others.iter().find(|(_, given)| given.is_some()) {
            Some(("--basic", _)) => fail(
                "for an MSX listing, use `build198x basic` with -o <out.cas>",
                exit::USAGE,
            ),
            Some((flag, _)) => fail(&format!("{flag} is not for the MSX"), exit::USAGE),
            None => match msx_tape(
                code, load, entry, output, name, speed, screen, border, force, fmt,
            ) {
                Ok(report) => {
                    println!("{report}");
                    ExitCode::SUCCESS
                }
                Err((message, code)) => fail(&message, code),
            },
        };
    }
    let (Some(machine), Some(code), Some(load), Some(output)) = (machine, code, load, output)
    else {
        return fail(
            &format!("--machine, --code, --load-address and -o are required\n\n{TAPE_USAGE}"),
            2,
        );
    };
    if !build198x::tape::MACHINES.contains(&machine) {
        return fail(
            &format!(
                "no tape master for `{machine}` yet; supported: {}",
                build198x::tape::MACHINES.join(", ")
            ),
            2,
        );
    }
    let address = |flag: &str, value: &str| -> Result<u16, ExitCode> {
        value
            .parse()
            .map_err(|_| fail(&format!("{flag} must be decimal 0..65535"), exit::USAGE))
    };
    let colour = |flag: &str, value: Option<&str>| -> Result<u8, ExitCode> {
        match value {
            None => Ok(0),
            Some(v) => v
                .parse()
                .ok()
                .filter(|c| *c <= 7)
                .ok_or_else(|| fail(&format!("{flag} must be 0..7"), exit::USAGE)),
        }
    };
    let load = match address("--load-address", load) {
        Ok(v) => v,
        Err(code) => return code,
    };
    let entry = match entry.map(|v| address("--entry", v)).transpose() {
        Ok(v) => v,
        Err(code) => return code,
    };
    if machine == "sinclair-zx-spectrum" {
        let others_only = [("--screen-mode", screen_mode), ("--palette", palette)];
        if let Some((flag, _)) = others_only.iter().find(|(_, given)| given.is_some()) {
            let message = format!("{flag} is for the BBC Micro and Amstrad CPC");
            return fail(&message, exit::USAGE);
        }
    }
    if machine != "sinclair-zx-spectrum" {
        let spectrum_only = [
            ("--basic", basic),
            ("--model", model),
            ("--code-name", code_name),
            ("--screen-name", screen_name),
            ("--paper", paper),
            ("--ink", ink),
        ];
        if let Some((flag, _)) = spectrum_only.iter().find(|(_, given)| given.is_some()) {
            return fail(&format!("{flag} is for the Spectrum"), exit::USAGE);
        }
        if machine == "acorn-bbc-micro" {
            if border.is_some() {
                return fail(
                    "--border is for the Spectrum and Amstrad CPC: the BBC Micro has none",
                    exit::USAGE,
                );
            }
            if speed.is_some() {
                return fail("--speed is for the Amstrad CPC and MSX", exit::USAGE);
            }
            let screen = match bbc_screen_options(screen, screen_mode, palette) {
                Ok(screen) => screen,
                Err(message) => return fail(message, exit::USAGE),
            };
            return bbc_tape(code, load, entry, output, name, screen, force, fmt);
        }
        let speed = match speed {
            None => build198x::tape::amstrad_cpc::Speed::default(),
            Some(id) => match build198x::tape::amstrad_cpc::speed_from_id(id) {
                Some(speed) => speed,
                None => return fail("--speed must be 1000 or 2000", exit::USAGE),
            },
        };
        let screen = match cpc_screen_options(screen, screen_mode, palette, border) {
            Ok(screen) => screen,
            Err(message) => return fail(message, exit::USAGE),
        };
        return cpc_tape(code, load, entry, output, name, speed, screen, force, fmt);
    }
    if speed.is_some() {
        return fail("--speed is for the Amstrad CPC and MSX", exit::USAGE);
    }
    // Outside its extra banks a 128K has a 48K's memory.
    let model_id = model.unwrap_or("48k");
    let model = match model_id {
        "128k" => build198x::tape::sinclair_zx_spectrum::Model::K48,
        id => match build198x::tape::sinclair_zx_spectrum::Model::from_id(id) {
            Some(m) => m,
            None => return fail("--model must be 48k, 16k or 128k", exit::USAGE),
        },
    };
    if basic.is_some() {
        let generated_only = [
            ("--entry", entry.is_some()),
            ("--border", border.is_some()),
            ("--paper", paper.is_some()),
            ("--ink", ink.is_some()),
        ];
        if let Some((flag, _)) = generated_only.iter().find(|(_, given)| *given) {
            return fail(
                &format!(
                    "{flag} sets up the generated loader; with --basic your listing does that"
                ),
                2,
            );
        }
    }
    let (border, paper, ink) = match (
        colour("--border", border),
        colour("--paper", paper),
        colour("--ink", ink),
    ) {
        (Ok(b), Ok(p), Ok(i)) => (b, p, i),
        (Err(code), _, _) | (_, Err(code), _) | (_, _, Err(code)) => return code,
    };

    let out = Path::new(output);
    let stem = out
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "program".to_owned());
    let name = name.map_or(stem, str::to_owned);
    let code_name = code_name.map_or_else(|| name.clone(), str::to_owned);
    let screen_name = screen_name.unwrap_or("screen");

    let inputs: Vec<&str> = ([Some(code), screen, basic].into_iter().flatten())
        .chain(banks.iter().map(|bank| bank.path))
        .collect();
    if let Err((message, code)) = check_master_output(out, "tap", &inputs, force) {
        return fail(message, code);
    }

    let payload = match std::fs::read(code) {
        Ok(v) => v,
        Err(e) => return fail(&format!("cannot read {code}: {e}"), exit::INPUT),
    };
    let screen_bytes = match screen.map(std::fs::read).transpose() {
        Ok(v) => v,
        Err(e) => {
            return fail(
                &format!("cannot read {}: {e}", screen.unwrap_or("")),
                exit::INPUT,
            );
        }
    };
    let basic_source = match basic.map(std::fs::read_to_string).transpose() {
        Ok(v) => v,
        Err(e) => {
            return fail(
                &format!("cannot read {}: {e}", basic.unwrap_or("")),
                exit::INPUT,
            );
        }
    };
    let loader = match &basic_source {
        Some(source) => build198x::tape::sinclair_zx_spectrum::Loader::Authored(source),
        None => build198x::tape::sinclair_zx_spectrum::Loader::Generated {
            border,
            paper,
            ink,
            entry,
        },
    };
    let bank_bytes = match read_banks(&banks) {
        Ok(v) => v,
        Err(e) => return fail(&e, exit::INPUT),
    };
    let banks = bank_blocks(&banks, &bank_bytes);
    let built = match build198x::tape::sinclair_zx_spectrum::build_with_banks(
        &build198x::tape::sinclair_zx_spectrum::Options {
            code: &payload,
            load_address: load,
            screen: screen_bytes.as_deref(),
            loader,
            model,
            name: &name,
            code_name: &code_name,
            screen_name,
        },
        &banks,
    ) {
        Ok(v) => v,
        Err(e) => {
            let code = basic_error_code(e.kind);
            let source = basic.unwrap_or("generated loader");
            let message = if e.line == 0 {
                e.message
            } else {
                format!("{source}:{}: {}", e.line, e.message)
            };
            return fail(&message, code);
        }
    };
    if let Err(e) = write_atomic(out, &built.bytes) {
        return fail(&e.to_string(), exit::OUTPUT);
    }

    let number = |v: Option<u16>| v.map_or_else(|| "null".to_owned(), |v| v.to_string());
    if fmt == AdfFormat::Json {
        println!(
            "{{\"converter_version\":\"{}\",\"status\":\"ok\",\"output\":\"{}\",\"machine\":\"{}\",\"format\":\"zx-spectrum-tap\",\"bytes\":{},\"model\":\"{}\",\"loader\":\"{}\",\"autorun\":{},\"loader_length\":{},\"clear\":{},\"screen\":\"{}\",\"code_length\":{},\"load_address\":{},\"entry\":{},\"banks\":{}}}",
            env!("CARGO_PKG_VERSION"),
            json_escape(output),
            machine,
            built.bytes.len(),
            model_id,
            if basic.is_some() {
                "authored"
            } else {
                "generated"
            },
            built.autorun,
            built.loader_length,
            number(built.clear),
            if built.test_card {
                "test-card"
            } else {
                "supplied"
            },
            payload.len(),
            load,
            number(built.entry),
            banks_report(&banks, fmt),
        );
    } else {
        let call = built
            .entry
            .map_or_else(String::new, |e| format!(", called at {e}"));
        let screen = if built.test_card {
            "test card"
        } else {
            "SCREEN$"
        };
        println!(
            "{output}: {} bytes; {} loader, {screen}, CODE {} bytes at {load}{call}{} ({})",
            built.bytes.len(),
            if basic.is_some() {
                "authored"
            } else {
                "generated"
            },
            payload.len(),
            banks_report(&banks, fmt),
            model_id.to_uppercase(),
        );
    }
    ExitCode::SUCCESS
}

/// A BBC Micro loading screen as the command line gives it: its file, mode and
/// palette.
type BbcScreen<'a> = (&'a str, build198x::tape::acorn_bbc_micro::Mode, Vec<u8>);

/// Read `--screen`, `--screen-mode` and `--palette` together.
fn bbc_screen_options<'a>(
    screen: Option<&'a str>,
    mode: Option<&str>,
    palette: Option<&str>,
) -> Result<Option<BbcScreen<'a>>, &'static str> {
    let Some(path) = screen else {
        return match (mode, palette) {
            (None, None) => Ok(None),
            _ => Err("--screen-mode and --palette need --screen"),
        };
    };
    let mode = mode
        .and_then(|m| m.parse().ok())
        .and_then(build198x::tape::acorn_bbc_micro::Mode::from_number)
        .ok_or("--screen needs --screen-mode 0 to 7")?;
    let palette: Result<Vec<u8>, _> = palette
        .iter()
        .flat_map(|p| p.split(','))
        .map(str::parse)
        .collect();
    let palette = palette.map_err(|_| "--palette is colours 0 to 15, as in 0,1,3,7")?;
    Ok(Some((path, mode, palette)))
}

/// What `--ram` accepts.
const RAM_SIZES: &str = "--ram is none, 3k, 8k, 16k or 24k";

/// The VIC-20's memory, from `--ram`.
fn vic_20_memory(ram: Option<&str>) -> Result<build198x::vic20::Memory, (String, u8)> {
    ram.map_or(Some(build198x::vic20::Memory::default()), |ram| {
        build198x::vic20::Memory::from_name(ram)
    })
    .ok_or_else(|| (RAM_SIZES.to_owned(), exit::USAGE))
}

/// The Commodore half of `tape`: a `.tap` that SHIFT and RUN/STOP load and
/// start. `vic_20` holds `--ram` if that is the machine.
#[allow(clippy::too_many_arguments)]
fn commodore_tape(
    vic_20: Option<Option<&str>>,
    code: Option<&str>,
    load: Option<&str>,
    entry: Option<&str>,
    output: Option<&str>,
    name: Option<&str>,
    force: bool,
    fmt: AdfFormat,
) -> Result<String, (String, u8)> {
    use build198x::tape::{commodore_c64, commodore_vic_20};
    let memory = vic_20.map(vic_20_memory).transpose()?;
    let id = if memory.is_some() {
        "commodore-vic-20"
    } else {
        "commodore-c64"
    };
    let usage = |message: String| (message, exit::USAGE);
    let (Some(path), Some(output)) = (code, output) else {
        return Err(usage(format!(
            "--machine, --code and -o are required\n\n{TAPE_USAGE}"
        )));
    };
    let address = |flag: &str, value: Option<&str>| {
        (value.map(str::parse::<u16>).transpose())
            .map_err(|_| usage(format!("{flag} must be decimal 0..65535")))
    };
    let load = address("--load-address", load)?;
    let entry = address("--entry", entry)?;
    d64_cli::check_load_address(path, load).map_err(|m| usage(m.to_owned()))?;
    let out = Path::new(output);
    check_master_output(out, "tap", &[path], force)
        .map_err(|(message, code)| (message.to_owned(), code))?;
    let payload =
        std::fs::read(path).map_err(|e| (format!("cannot read {path}: {e}"), exit::INPUT))?;
    let (load_address, code) = d64_cli::split_load_address(path, &payload, load)?;
    let program = build198x::c64::Program::Code {
        code,
        load_address,
        entry,
    };
    // A name taken from the file is made to fit; one asked for is not.
    let stem = (out.file_stem()).map_or_else(String::new, |s| {
        commodore_c64::tape_name(&s.to_string_lossy())
    });
    let name = name.unwrap_or(&stem);
    let built = match memory {
        Some(memory) => commodore_vic_20::build(&program, memory, name),
        None => commodore_c64::build(&program, name),
    };
    let built = built.map_err(|e| (e.message, basic_error_code(e.kind)))?;
    write_atomic(out, &built.bytes).map_err(|e| (e.to_string(), exit::OUTPUT))?;
    let files = built.files.iter();
    Ok(if fmt == AdfFormat::Json {
        let files: Vec<_> = files
            .map(|(name, load, length)| {
                format!(
                    "{{\"name\":\"{}\",\"load_address\":{load},\"length\":{length}}}",
                    json_escape(name)
                )
            })
            .collect();
        format!(
            "{{\"converter_version\":\"{}\",\"status\":\"ok\",\"output\":\"{}\",\"machine\":\"{id}\",\"format\":\"commodore-c64-tap\",\"bytes\":{},\"files\":[{}]}}",
            env!("CARGO_PKG_VERSION"),
            json_escape(output),
            built.bytes.len(),
            files.join(",")
        )
    } else {
        let files: Vec<_> = files
            .map(|(name, load, length)| format!("\"{name}\" {length} bytes at {load}"))
            .collect();
        format!(
            "{output}: {} bytes; start it with SHIFT and RUN/STOP; {}",
            built.bytes.len(),
            files.join(", ")
        )
    })
}

/// An Amstrad CPC loading screen as the command line gives it.
struct CpcScreen<'a> {
    path: &'a str,
    mode: u8,
    palette: Vec<u8>,
    border: Option<u8>,
}

/// Read `--screen`, `--screen-mode`, `--palette` and `--border` together.
fn cpc_screen_options<'a>(
    screen: Option<&'a str>,
    mode: Option<&str>,
    palette: Option<&str>,
    border: Option<&str>,
) -> Result<Option<CpcScreen<'a>>, &'static str> {
    let Some(path) = screen else {
        return match (mode, palette, border) {
            (None, None, None) => Ok(None),
            _ => Err("--screen-mode, --palette and --border need --screen"),
        };
    };
    let mode = mode
        .and_then(|m| m.parse().ok())
        .filter(|m| build198x::tape::amstrad_cpc::inks(*m).is_some())
        .ok_or("--screen needs --screen-mode 0 to 2")?;
    let palette: Result<Vec<u8>, _> = palette
        .iter()
        .flat_map(|p| p.split(','))
        .map(str::parse)
        .collect();
    let palette = palette.map_err(|_| "--palette is colours 0 to 26, as in 0,26,6,24")?;
    let border = border
        .map(str::parse)
        .transpose()
        .map_err(|_| "--border is a colour 0 to 26")?;
    Ok(Some(CpcScreen {
        path,
        mode,
        palette,
        border,
    }))
}

/// Refuse a tape or disc output with the wrong extension, one that is also an input,
/// or one that already exists without `--force`.
fn check_master_output(
    out: &Path,
    extension: &str,
    inputs: &[&str],
    force: bool,
) -> Result<(), (&'static str, u8)> {
    if !out
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(extension))
    {
        let message = match extension {
            "cdt" => "output must have a .cdt extension",
            "uef" => "output must have a .uef extension",
            "ssd" => "output must have a .ssd extension",
            "dsk" => "output must have a .dsk extension",
            "d64" => "output must have a .d64 extension",
            "st" => "output must have a .st extension",
            "crt" => "output must have a .crt extension",
            "sms" => "output must have a .sms extension",
            "md" => "output must have a .md or .bin extension",
            "cas" => "output must have a .cas or .wav extension",
            _ => "output must have a .tap extension",
        };
        return Err((message, exit::USAGE));
    }
    // Canonical paths catch aliases and symlinks, as in `plus3`.
    if let Ok(canonical) = out.canonicalize()
        && inputs
            .iter()
            .any(|p| Path::new(p).canonicalize().is_ok_and(|p| p == canonical))
    {
        return Err(("output aliases an input", exit::OUTPUT));
    }
    if out.symlink_metadata().is_ok() && !force {
        return Err(("output already exists (use --force)", exit::OUTPUT));
    }
    Ok(())
}

/// The Amstrad CPC half of `build198x tape`: one machine-code file, with a
/// loading screen and the loader that shows it if one is given.
#[allow(clippy::too_many_arguments)]
fn cpc_tape(
    code: &str,
    load_address: u16,
    entry: Option<u16>,
    output: &str,
    name: Option<&str>,
    speed: build198x::tape::amstrad_cpc::Speed,
    screen: Option<CpcScreen<'_>>,
    force: bool,
    fmt: AdfFormat,
) -> ExitCode {
    use build198x::tape::amstrad_cpc::{NAME_LENGTH, Options, Screen, build};
    let fail = |message: &str, code| {
        eprintln!("build198x tape: {message}");
        ExitCode::from(code)
    };
    let out = Path::new(output);
    let inputs: Vec<&str> = std::iter::once(code)
        .chain(screen.as_ref().map(|s| s.path))
        .collect();
    if let Err((message, code)) = check_master_output(out, "cdt", &inputs, force) {
        return fail(message, code);
    }
    let payload = match std::fs::read(code) {
        Ok(v) => v,
        Err(e) => return fail(&format!("cannot read {code}: {e}"), exit::INPUT),
    };
    let picture = match screen.as_ref().map(|s| (s.path, std::fs::read(s.path))) {
        None => Vec::new(),
        Some((_, Ok(v))) => v,
        Some((path, Err(e))) => {
            return fail(&format!("cannot read {path}: {e}"), exit::INPUT);
        }
    };
    // A name taken from the file is cut to fit; one asked for is not.
    let stem: String = out
        .file_stem()
        .map(|s| s.to_string_lossy().chars().take(NAME_LENGTH).collect())
        .unwrap_or_default();
    let built = match build(&Options {
        code: &payload,
        load_address,
        entry,
        name: name.unwrap_or(&stem),
        speed,
        screen: screen.as_ref().map(|s| Screen {
            data: &picture,
            mode: s.mode,
            palette: &s.palette,
            border: s.border,
        }),
    }) {
        Ok(v) => v,
        Err(e) => return fail(&e.message, basic_error_code(e.kind)),
    };
    if let Err(e) = write_atomic(out, &built.bytes) {
        return fail(&e.to_string(), exit::OUTPUT);
    }
    let mode = screen.as_ref().map(|s| s.mode);
    if fmt == AdfFormat::Json {
        let mode = mode.map_or_else(|| "null".to_owned(), |m| m.to_string());
        println!(
            "{{\"converter_version\":\"{}\",\"status\":\"ok\",\"output\":\"{}\",\"machine\":\"amstrad-cpc\",\"format\":\"amstrad-cpc-cdt\",\"bytes\":{},\"name\":\"{}\",\"baud\":{},\"blocks\":{},\"code_length\":{},\"load_address\":{load_address},\"entry\":{},\"screen_mode\":{mode}}}",
            env!("CARGO_PKG_VERSION"),
            json_escape(output),
            built.bytes.len(),
            json_escape(&built.name),
            speed.baud(),
            built.blocks,
            payload.len(),
            built.entry,
        );
    } else {
        let screen = mode.map_or_else(String::new, |m| format!(" MODE {m} loading screen,"));
        println!(
            "{output}: {} bytes; \"{}\",{screen} CODE {} bytes at {load_address} in {} block{}, started at {} ({} baud)",
            built.bytes.len(),
            built.name,
            payload.len(),
            built.blocks,
            if built.blocks == 1 { "" } else { "s" },
            built.entry,
            speed.baud(),
        );
    }
    ExitCode::SUCCESS
}

/// The BBC Micro half of `build198x tape`: one machine-code file, with a
/// loading screen and the loader that shows it if one is given.
#[allow(clippy::too_many_arguments)]
fn bbc_tape(
    code: &str,
    load_address: u16,
    entry: Option<u16>,
    output: &str,
    name: Option<&str>,
    screen: Option<BbcScreen<'_>>,
    force: bool,
    fmt: AdfFormat,
) -> ExitCode {
    use build198x::tape::acorn_bbc_micro::{Options, Screen, build};
    let fail = |message: &str, code| {
        eprintln!("build198x tape: {message}");
        ExitCode::from(code)
    };
    let out = Path::new(output);
    let inputs: Vec<&str> = std::iter::once(code)
        .chain(screen.as_ref().map(|(path, _, _)| *path))
        .collect();
    if let Err((message, code)) = check_master_output(out, "uef", &inputs, force) {
        return fail(message, code);
    }
    let payload = match std::fs::read(code) {
        Ok(v) => v,
        Err(e) => return fail(&format!("cannot read {code}: {e}"), exit::INPUT),
    };
    let picture = match screen.as_ref().map(|(path, _, _)| std::fs::read(path)) {
        None => Vec::new(),
        Some(Ok(v)) => v,
        Some(Err(e)) => {
            let path = inputs.last().copied().unwrap_or_default();
            return fail(&format!("cannot read {path}: {e}"), exit::INPUT);
        }
    };
    // A name taken from the file is made to fit; one asked for is not.
    let name = name.map_or_else(
        || {
            let stem = out.file_stem().unwrap_or_default().to_string_lossy();
            build198x::basic::bbc_tape_name(&stem)
        },
        str::to_owned,
    );
    let built = match build(&Options {
        code: &payload,
        load_address,
        entry,
        name: &name,
        screen: screen.as_ref().map(|(_, mode, palette)| Screen {
            data: &picture,
            mode: *mode,
            palette,
        }),
    }) {
        Ok(v) => v,
        Err(e) => return fail(&e.message, basic_error_code(e.kind)),
    };
    if let Err(e) = write_atomic(out, &built.bytes) {
        return fail(&e.to_string(), exit::OUTPUT);
    }
    let mode = screen.as_ref().map(|(_, mode, _)| mode.number);
    if fmt == AdfFormat::Json {
        let mode = mode.map_or_else(|| "null".to_owned(), |m| m.to_string());
        println!(
            "{{\"converter_version\":\"{}\",\"status\":\"ok\",\"output\":\"{}\",\"machine\":\"acorn-bbc-micro\",\"format\":\"acorn-uef\",\"bytes\":{},\"name\":\"{}\",\"blocks\":{},\"code_length\":{},\"load_address\":{load_address},\"entry\":{},\"screen_mode\":{mode}}}",
            env!("CARGO_PKG_VERSION"),
            json_escape(output),
            built.bytes.len(),
            json_escape(&name),
            built.blocks,
            payload.len(),
            built.entry,
        );
    } else {
        let screen = mode.map_or_else(String::new, |m| format!(" MODE {m} loading screen,"));
        println!(
            "{output}: {} bytes; \"{name}\",{screen} CODE {} bytes at {load_address} in {} block{}, started at {}",
            built.bytes.len(),
            payload.len(),
            built.blocks,
            if built.blocks == 1 { "" } else { "s" },
            built.entry,
        );
    }
    ExitCode::SUCCESS
}

/// `build198x basic <in.bas> --machine <id> -o <out> [--name <name>]
/// [--no-autorun] [--dialect <version>] [--ascii] [--ram <size>] [--speed <baud>]
/// [--format text|json]` —
/// tokenise a listing and write the file its machine loads (`.tap` for the
/// Spectrum, `.prg` or `.tap` for the C64 and VIC-20, `.uef` for the BBC Micro,
/// `.cdt` for the CPC, `.cas` or `.wav` for the MSX).
///
/// The output is written atomically but without a clobber check: a Makefile
/// rebuilds its outputs in place. Nothing is written when the listing fails
/// lint or tokenisation. `--format` reuses the adf verbs' text/JSON switch.
fn basic_command(args: &[String]) -> ExitCode {
    if args.first().is_some_and(|a| a == "lint") {
        return basic_lint(&args[1..]);
    }
    let (fmt, args) = match adf_take_format(args) {
        Ok(v) => v,
        Err(e) => return basic_arg_error(&e),
    };
    let mut in_path: Option<&String> = None;
    let mut out_path: Option<&String> = None;
    let mut machine: Option<build198x::basic::Machine> = None;
    let mut name: Option<String> = None;
    let mut autorun = true;
    let mut dialect: Option<&String> = None;
    let mut ascii = false;
    let mut ram: Option<&String> = None;
    let mut speed: Option<&String> = None;
    let mut force = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                println!("{}\n\n{}", basic_usage(), exit::POINTER);
                return ExitCode::SUCCESS;
            }
            "--machine" => {
                i += 1;
                match args.get(i) {
                    Some(v) => match build198x::basic::Machine::from_id(v) {
                        Some(m) => machine = Some(m),
                        None => {
                            return basic_arg_error(&format!(
                                "unknown machine `{v}` (use sinclair-zx-spectrum, commodore-c64, commodore-vic-20, acorn-bbc-micro, amstrad-cpc or microsoft-msx1)"
                            ));
                        }
                    },
                    None => return basic_arg_error("--machine needs an id"),
                }
            }
            "-o" | "--output" => {
                i += 1;
                match args.get(i) {
                    Some(v) => out_path = Some(v),
                    None => return basic_arg_error("-o needs a path"),
                }
            }
            "--name" => {
                i += 1;
                match args.get(i) {
                    Some(v) => name = Some(v.clone()),
                    None => return basic_arg_error("--name needs a value"),
                }
            }
            "--dialect" => {
                i += 1;
                match args.get(i) {
                    Some(v) => dialect = Some(v),
                    None => return basic_arg_error("--dialect needs a version"),
                }
            }
            "--ascii" => ascii = true,
            "--ram" => {
                i += 1;
                match args.get(i) {
                    Some(v) => ram = Some(v),
                    None => return basic_arg_error("--ram needs a size"),
                }
            }
            "--speed" => {
                i += 1;
                match args.get(i) {
                    Some(v) => speed = Some(v),
                    None => return basic_arg_error("--speed needs a value"),
                }
            }
            "--no-autorun" => autorun = false,
            "--force" => force = true,
            other if other.starts_with('-') && other.len() > 1 => {
                return basic_arg_error(&format!("unknown flag `{other}`"));
            }
            _ => {
                if in_path.is_some() {
                    return basic_arg_error("more than one listing given");
                }
                in_path = Some(&args[i]);
            }
        }
        i += 1;
    }

    let Some(in_path) = in_path else {
        return basic_arg_error("no listing given");
    };
    let Some(machine) = machine else {
        return basic_arg_error("no machine given (--machine <id>)");
    };
    let machine = match basic_dialect(machine, dialect) {
        Ok(m) => m,
        Err(e) => return basic_arg_error(&e),
    };
    let machine = match ram {
        None => machine,
        Some(ram) => match machine.with_ram(ram) {
            Some(m) => m,
            None if matches!(machine, build198x::basic::Machine::CommodoreVic20(_)) => {
                return basic_arg_error(RAM_SIZES);
            }
            None => return basic_arg_error("--ram is for the VIC-20"),
        },
    };
    let msx = machine == build198x::basic::Machine::MicrosoftMsx1;
    let cpc_ascii = match (ascii, machine) {
        (true, build198x::basic::Machine::AmstradCpc(basic)) => Some(basic),
        (true, _) if !msx => return basic_arg_error("--ascii is for the Amstrad CPC and MSX"),
        _ => None,
    };
    if speed.is_some() && !msx {
        return basic_arg_error("--speed is for the MSX");
    }
    let Some(out_path) = out_path else {
        return basic_arg_error(&format!(
            "no output path given (-o <out.{}>)",
            machine.extension()
        ));
    };
    let out = Path::new(out_path);
    let has_extension = |extension| {
        out.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(extension))
    };
    let has_tape = matches!(
        machine,
        build198x::basic::Machine::CommodoreC64 | build198x::basic::Machine::CommodoreVic20(_)
    );
    let commodore_tape = has_tape && has_extension("tap");
    let sound = msx && has_extension("wav");
    if !commodore_tape && !sound && !has_extension(machine.extension()) {
        let or_tape = if has_tape {
            " or .tap"
        } else if msx {
            " or .wav"
        } else {
            ""
        };
        return basic_arg_error(&format!(
            "{out_path}: {} builds a .{}{or_tape} file",
            machine.id(),
            machine.extension()
        ));
    }
    let image = match msx_image(out, speed.map(String::as_str)) {
        Ok(image) => image,
        Err(e) => return basic_arg_error(e),
    };

    let source = match std::fs::read_to_string(in_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("build198x basic: cannot read {in_path}: {e}");
            return ExitCode::from(exit::INPUT);
        }
    };

    // Building lints first, so a Makefile cannot build a listing that fails.
    match build198x::basic::lint::check(machine, &source) {
        Ok(findings) if findings.is_empty() => {}
        Ok(findings) => {
            for f in &findings {
                eprintln!(
                    "{in_path}:{}:{}: {}: {}",
                    f.line, f.column, f.rule, f.message
                );
            }
            eprintln!(
                "build198x basic: {in_path} fails lint; nothing written \
                 (`build198x basic lint --fix` mends listing-form and stored-space)"
            );
            return ExitCode::from(exit::INPUT);
        }
        Err(e) if e.line == 0 => {
            eprintln!("{in_path}: {}", e.message);
            return ExitCode::from(exit::INPUT);
        }
        Err(e) => {
            eprintln!("{in_path}:{}: {}", e.line, e.message);
            return ExitCode::from(exit::INPUT);
        }
    }

    // The tape header name defaults to the output's stem, which the builder
    // cuts to what the machine's header holds.
    let name = name.unwrap_or_else(|| {
        out.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    });

    let built = match cpc_ascii {
        _ if msx => build198x::basic::build_msx(&source, &name, ascii, image),
        Some(basic) => build198x::basic::build_ascii(basic, &source, &name),
        None if commodore_tape => match machine {
            build198x::basic::Machine::CommodoreVic20(memory) => {
                build198x::basic::build_vic_20_tape(&source, memory, &name)
            }
            _ => build198x::basic::build_c64_tape(&source, &name),
        },
        None => build198x::basic::build(machine, &source, &name, autorun),
    };
    let built = match built {
        Ok(b) => b,
        Err(e) if e.line == 0 => {
            eprintln!("{in_path}: {}", e.message);
            return ExitCode::from(basic_error_code(e.kind));
        }
        Err(e) => {
            eprintln!("{in_path}:{}: {}", e.line, e.message);
            return ExitCode::from(basic_error_code(e.kind));
        }
    };

    if aliases_input(out, &[in_path]) {
        eprintln!(
            "build198x basic: {} is the listing being built; write to another path",
            out.display()
        );
        return ExitCode::from(exit::OUTPUT);
    }
    // Replacing a built file needs --force, as with every other output.
    if !force && out.symlink_metadata().is_ok() {
        eprintln!(
            "build198x basic: {} exists (pass --force to replace it)",
            out.display()
        );
        return ExitCode::from(exit::OUTPUT);
    }
    if let Err(e) = write_atomic(out, &built.bytes) {
        eprintln!("build198x basic: {e}");
        return ExitCode::from(exit::OUTPUT);
    }

    let line = match fmt {
        AdfFormat::Text => basic_text(machine, out_path, &built),
        AdfFormat::Json => basic_json(machine, in_path, out_path, &built),
    };
    println!("{line}");
    ExitCode::SUCCESS
}

/// The MSX tape image an output path and `--speed` ask for.
fn msx_image(
    out: &Path,
    speed: Option<&str>,
) -> Result<build198x::tape::microsoft_msx1::Image, &'static str> {
    use build198x::tape::microsoft_msx1::{Image, Speed, speed_from_id};
    let wav = (out.extension()).is_some_and(|e| e.eq_ignore_ascii_case("wav"));
    match (wav, speed) {
        (true, None) => Ok(Image::Wav(Speed::default())),
        (true, Some(id)) => speed_from_id(id)
            .map(Image::Wav)
            .ok_or("--speed must be 1200 or 2400"),
        (false, None) => Ok(Image::Cas),
        (false, Some(_)) => Err("--speed is for a .wav: a .cas has no speed"),
    }
}

/// The MSX half of `build198x tape`: one machine-code file, with a loader if
/// it has a loading screen.
#[allow(clippy::too_many_arguments)]
fn msx_tape(
    code: Option<&str>,
    load: Option<&str>,
    entry: Option<&str>,
    output: Option<&str>,
    name: Option<&str>,
    speed: Option<&str>,
    screen: Option<&str>,
    border: Option<&str>,
    force: bool,
    fmt: AdfFormat,
) -> Result<String, (String, u8)> {
    use build198x::tape::microsoft_msx1::{Image, Options, Screen, build, tape_name};
    let usage = |message: String| (message, exit::USAGE);
    let (Some(path), Some(load), Some(output)) = (code, load, output) else {
        return Err(usage(format!(
            "--machine, --code, --load-address and -o are required\n\n{TAPE_USAGE}"
        )));
    };
    let address = |flag: &str, value: &str| {
        (value.parse::<u16>()).map_err(|_| usage(format!("{flag} must be decimal 0..65535")))
    };
    let load_address = address("--load-address", load)?;
    let entry = entry.map(|v| address("--entry", v)).transpose()?;
    let out = Path::new(output);
    let image = msx_image(out, speed).map_err(|m| usage(m.to_owned()))?;
    let extension = match image {
        Image::Cas => "cas",
        Image::Wav(_) => "wav",
    };
    if border.is_some() && screen.is_none() {
        return Err(usage("--border needs --screen".to_owned()));
    }
    let border = (border.map(str::parse::<u8>).transpose())
        .ok()
        .filter(|colour| colour.is_none_or(|c| c <= 15))
        .ok_or_else(|| usage("--border must be 0..15".to_owned()))?;
    let inputs: Vec<&str> = std::iter::once(path).chain(screen).collect();
    check_master_output(out, extension, &inputs, force)
        .map_err(|(message, code)| (message.to_owned(), code))?;
    let read = |path: &str| {
        std::fs::read(path).map_err(|e| (format!("cannot read {path}: {e}"), exit::INPUT))
    };
    let payload = read(path)?;
    let picture = screen.map(read).transpose()?;
    // A name taken from the file is made to fit; one asked for is not.
    let stem = (out.file_stem()).map_or_else(String::new, |s| tape_name(&s.to_string_lossy()));
    let name = name.unwrap_or(&stem);
    let built = build(&Options {
        code: &payload,
        load_address,
        entry,
        name,
        image,
        screen: picture.as_deref().map(|data| Screen { data, border }),
    })
    .map_err(|e| (e.message, basic_error_code(e.kind)))?;
    write_atomic(out, &built.bytes).map_err(|e| (e.to_string(), exit::OUTPUT))?;
    let baud = match image {
        Image::Cas => None,
        Image::Wav(speed) => Some(speed.baud()),
    };
    let (bytes, length, entry) = (built.bytes.len(), payload.len(), built.entry);
    Ok(if fmt == AdfFormat::Json {
        format!(
            "{{\"converter_version\":\"{}\",\"status\":\"ok\",\"output\":\"{}\",\"machine\":\"microsoft-msx1\",\"format\":\"microsoft-msx-{extension}\",\"bytes\":{bytes},\"name\":\"{}\",\"baud\":{},\"code_length\":{length},\"load_address\":{load_address},\"entry\":{entry},\"screen\":{}}}",
            env!("CARGO_PKG_VERSION"),
            json_escape(output),
            json_escape(name),
            baud.map_or_else(|| "null".to_owned(), |b| b.to_string()),
            picture.is_some(),
        )
    } else {
        let (screen, start) = if picture.is_some() {
            (" loading screen,", "RUN\"CAS:\"")
        } else {
            ("", "BLOAD\"CAS:\",R")
        };
        let baud = baud.map_or_else(String::new, |b| format!(" ({b} baud)"));
        format!(
            "{output}: {bytes} bytes; \"{name}\",{screen} CODE {length} bytes at {load_address}, started at {entry}; start it with {start}{baud}"
        )
    })
}

/// The machine with the BASIC `--dialect` picks, or what is wrong with it.
fn basic_dialect(
    machine: build198x::basic::Machine,
    dialect: Option<&String>,
) -> Result<build198x::basic::Machine, String> {
    let Some(dialect) = dialect else {
        return Ok(machine);
    };
    if !matches!(machine, build198x::basic::Machine::AmstradCpc(_)) {
        return Err("--dialect is for the Amstrad CPC".to_owned());
    }
    machine
        .with_dialect(dialect)
        .ok_or_else(|| format!("unknown dialect `{dialect}` (use 1.0 or 1.1)"))
}

/// `build198x basic lint <in.bas>... --machine <id> [--dialect <version>]
/// [--fix] [--format text|json]` — report every lint finding as `path:line:column: rule:
/// message`. With `--fix`, a listing that changes is rewritten to its listed
/// form first (atomically; an unchanged file is not touched), then checked
/// again, so what is printed is what remains.
///
/// Exits 0 when nothing remains and 1 on any finding. A listing that can't be
/// read or lexed (3) or rewritten (5) outranks findings.
fn basic_lint(args: &[String]) -> ExitCode {
    let (fmt, args) = match adf_take_format(args) {
        Ok(v) => v,
        Err(e) => return basic_lint_arg_error(&e),
    };
    let mut paths: Vec<&String> = Vec::new();
    let mut machine: Option<build198x::basic::Machine> = None;
    let mut dialect: Option<&String> = None;
    let mut fix = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                println!("{}\n\n{}", basic_lint_usage(), exit::POINTER);
                return ExitCode::SUCCESS;
            }
            "--machine" => {
                i += 1;
                match args.get(i) {
                    Some(v) => match build198x::basic::Machine::from_id(v) {
                        Some(m) => machine = Some(m),
                        None => {
                            return basic_lint_arg_error(&format!(
                                "unknown machine `{v}` (use sinclair-zx-spectrum, commodore-c64, commodore-vic-20, acorn-bbc-micro, amstrad-cpc or microsoft-msx1)"
                            ));
                        }
                    },
                    None => return basic_lint_arg_error("--machine needs an id"),
                }
            }
            "--dialect" => {
                i += 1;
                match args.get(i) {
                    Some(v) => dialect = Some(v),
                    None => return basic_lint_arg_error("--dialect needs a version"),
                }
            }
            "--fix" => fix = true,
            other if other.starts_with('-') && other.len() > 1 => {
                return basic_lint_arg_error(&format!("unknown flag `{other}`"));
            }
            _ => paths.push(&args[i]),
        }
        i += 1;
    }
    if paths.is_empty() {
        return basic_lint_arg_error("no listing given");
    }
    let Some(machine) = machine else {
        return basic_lint_arg_error("no machine given (--machine <id>)");
    };
    let machine = match basic_dialect(machine, dialect) {
        Ok(m) => m,
        Err(e) => return basic_lint_arg_error(&e),
    };

    let mut failed: Option<u8> = None;
    let mut remaining: Vec<(&str, build198x::basic::lint::Finding)> = Vec::new();
    let mut fixed: Vec<&str> = Vec::new();
    for path in paths {
        match basic_lint_file(machine, path, fix) {
            Ok((findings, rewritten)) => {
                if rewritten {
                    fixed.push(path);
                }
                remaining.extend(findings.into_iter().map(|f| (path.as_str(), f)));
            }
            Err((code, message)) => {
                eprintln!("{message}");
                failed = failed.or(Some(code));
            }
        }
    }

    match fmt {
        AdfFormat::Text => {
            for path in &fixed {
                eprintln!("{path}: rewritten to its listed form");
            }
            for (path, f) in &remaining {
                println!("{path}:{}:{}: {}: {}", f.line, f.column, f.rule, f.message);
            }
        }
        AdfFormat::Json => println!("{}", basic_lint_json(machine, &fixed, &remaining)),
    }
    // A listing that couldn't be read or written outranks findings: the
    // check didn't finish.
    match failed {
        Some(code) => ExitCode::from(code),
        None if !remaining.is_empty() => ExitCode::from(exit::CHECK_FAILED),
        None => ExitCode::SUCCESS,
    }
}

/// Lint one listing, fixing it first when asked. Returns the findings left
/// and whether the file was rewritten, or a message naming the file (and
/// the source line, when there is one) when it cannot be read, lexed or
/// written.
fn basic_lint_file(
    machine: build198x::basic::Machine,
    path: &str,
    fix: bool,
) -> Result<(Vec<build198x::basic::lint::Finding>, bool), (u8, String)> {
    use build198x::basic::lint;
    let describe = |e: build198x::basic::Error| {
        let message = if e.line == 0 {
            format!("{path}: {}", e.message)
        } else {
            format!("{path}:{}: {}", e.line, e.message)
        };
        (basic_error_code(e.kind), message)
    };
    let mut source = std::fs::read_to_string(path).map_err(|e| {
        (
            exit::INPUT,
            format!("build198x basic lint: cannot read {path}: {e}"),
        )
    })?;
    let mut rewritten = false;
    if fix && let Some(new) = lint::fix(machine, &source).map_err(describe)? {
        write_atomic(Path::new(path), new.as_bytes())
            .map_err(|e| (exit::OUTPUT, format!("build198x basic lint: {e}")))?;
        source = new;
        rewritten = true;
    }
    let findings = lint::check(machine, &source).map_err(describe)?;
    Ok((findings, rewritten))
}

fn basic_lint_json(
    machine: build198x::basic::Machine,
    fixed: &[&str],
    remaining: &[(&str, build198x::basic::lint::Finding)],
) -> String {
    let fixed: Vec<String> = fixed
        .iter()
        .map(|p| format!("\"{}\"", json_escape(p)))
        .collect();
    let findings: Vec<String> = remaining
        .iter()
        .map(|(path, f)| {
            format!(
                "{{\"path\":\"{}\",\"line\":{},\"column\":{},\"rule\":\"{}\",\"message\":\"{}\"}}",
                json_escape(path),
                f.line,
                f.column,
                f.rule,
                json_escape(&f.message)
            )
        })
        .collect();
    format!(
        "{{\"tool_version\":\"{}\",\"machine\":\"{}\",\"fixed\":[{}],\"findings\":[{}]}}",
        json_escape(env!("CARGO_PKG_VERSION")),
        machine.id(),
        fixed.join(","),
        findings.join(",")
    )
}

fn basic_lint_arg_error(msg: &str) -> ExitCode {
    eprintln!("build198x basic lint: {msg}\n\n{}", basic_lint_usage());
    ExitCode::from(exit::USAGE)
}

fn basic_lint_usage() -> String {
    format!(
        "{name} basic lint — check BASIC listings against what the machine lists\n\n\
         usage:\n\
         \x20 {name} basic lint <in.bas>... --machine <id> [--dialect <version>] [--fix]\n\
         \x20                      [--format text|json]\n\n\
         Prints path:line:column: rule: message for each finding. The rules:\n\
         \x20 listing-form      a line that differs from what LIST prints (all)\n\
         \x20 stored-space      a space the ROM stores and lists (Spectrum)\n\
         \x20 string-var-name   a string variable longer than one letter (Spectrum)\n\
         \x20 keyword-var-name  a variable named like a keyword (Spectrum)\n\
         \x20 statement-keyword a statement not starting with a keyword (Spectrum)\n\
         \x20 keyword-in-name   a keyword with name letters on both sides (C64, VIC-20)\n\
         \x20 var-name-clash    names sharing their first two characters (C64, VIC-20)\n\
         \x20 proc-name-gap     a space between PROC or FN and its name (BBC Micro)\n\
         \x20 line-order        a duplicate or descending line number (all)\n\n\
         options:\n\
         \x20 --machine <id>         sinclair-zx-spectrum | commodore-c64 |\n\
         \x20                        commodore-vic-20 | acorn-bbc-micro |\n\
         \x20                        amstrad-cpc | microsoft-msx1 (required)\n\
         \x20 --dialect <version>    Amstrad CPC BASIC: 1.0 (default) or 1.1\n\
         \x20 --fix                  rewrite each listing to its listed form (mends\n\
         \x20                        listing-form and stored-space), then report\n\
         \x20                        what remains; unchanged files are not touched\n\
         \x20 --format <text|json>   report format (default text)\n\n\
         Findings exit 1. A listing that can't be read or lexed exits 3, and one\n\
         --fix can't rewrite exits 5; either outranks findings.",
        name = env!("CARGO_PKG_NAME")
    )
}

fn basic_text(
    machine: build198x::basic::Machine,
    out_path: &str,
    built: &build198x::basic::Built,
) -> String {
    let autorun = match built.autorun {
        Some(line) => format!("runs from line {line}"),
        None if built.bytes.starts_with(b"C64-TAPE-RAW") => {
            "start it with SHIFT and RUN/STOP".to_owned()
        }
        None => "does not run by itself".to_owned(),
    };
    format!(
        "{out_path}: {} BASIC, {} lines, {} bytes, {autorun}",
        machine.id(),
        built.lines,
        built.program_length
    )
}

fn basic_json(
    machine: build198x::basic::Machine,
    in_path: &str,
    out_path: &str,
    built: &build198x::basic::Built,
) -> String {
    let autorun = built
        .autorun
        .map_or_else(|| "null".to_owned(), |line| line.to_string());
    format!(
        "{{\"tool_version\":\"{}\",\"machine\":\"{}\",\"input\":\"{}\",\"output\":\"{}\",\"lines\":{},\"program_length\":{},\"autorun\":{autorun}}}",
        json_escape(env!("CARGO_PKG_VERSION")),
        machine.id(),
        json_escape(in_path),
        json_escape(out_path),
        built.lines,
        built.program_length
    )
}

/// The exit code for a BASIC build error of this kind.
fn basic_error_code(kind: build198x::basic::Kind) -> u8 {
    match kind {
        build198x::basic::Kind::Argument => exit::USAGE,
        build198x::basic::Kind::Input => exit::INPUT,
        build198x::basic::Kind::Build => exit::BUILD,
    }
}

fn basic_arg_error(msg: &str) -> ExitCode {
    eprintln!("build198x basic: {msg}\n\n{}", basic_usage());
    ExitCode::from(exit::USAGE)
}

fn basic_usage() -> String {
    format!(
        "{name} basic — build a BASIC listing into the file its machine loads\n\n\
         usage:\n\
         \x20 {name} basic <in.bas> --machine <id> -o <out> [options]\n\
         \x20 {name} basic lint <in.bas>... --machine <id> [--fix]   (see `basic lint --help`)\n\n\
         The listing is plain text, one numbered line per source line, written\n\
         as the machine's LIST shows it. It must pass `basic lint` before it is\n\
         built. Errors name the source line (in.bas:12: ...) and write nothing.\n\n\
         options:\n\
         \x20 --machine <id>         sinclair-zx-spectrum | commodore-c64 |\n\
         \x20                        commodore-vic-20 | acorn-bbc-micro |\n\
         \x20                        amstrad-cpc | microsoft-msx1 (required)\n\
         \x20 -o, --output <path>    the file to write (required): .tap for the\n\
         \x20                        Spectrum, .prg or a .tap tape for the C64 and\n\
         \x20                        VIC-20,\n\
         \x20                        .uef for the BBC Micro, .cdt for the CPC,\n\
         \x20                        .cas for the MSX, or .wav to play into one\n\
         \x20 --name <name>          tape header name (default: the -o file stem),\n\
         \x20                        cut to 10 characters, 16 on the CPC and\n\
         \x20                        Commodores, or 6 on the MSX; a .prg has none\n\
         \x20 --ram <size>           RAM added to the VIC-20: none (default), 3k, 8k,\n\
         \x20                        16k or 24k; it decides where the program goes\n\
         \x20 --dialect <version>    Amstrad CPC BASIC: 1.0 (default), which every\n\
         \x20                        model runs, or 1.1 for the 664 and 6128\n\
         \x20 --ascii                write the listing as plain text, as\n\
         \x20                        SAVE\"name\",A does (Amstrad CPC), or\n\
         \x20                        SAVE\"CAS:name\" (MSX)\n\
         \x20 --speed <1200|2400>    baud, for an MSX .wav (default 1200)\n\
         \x20 --no-autorun           write a tape that loads without running\n\
         \x20                        (Spectrum; default: run from the first line)\n\
         \x20 --force                replace an existing output (refused without it)\n\
         \x20 --format <text|json>   report format (default text)\n\n\
         Outputs are written atomically. An existing output is replaced only\n\
         with --force; a Makefile rule can start with `rm -f $@` instead.",
        name = env!("CARGO_PKG_NAME")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_escape_passes_plain_text_through() {
        assert_eq!(json_escape("plain text 123"), "plain text 123");
    }

    #[test]
    fn json_escape_handles_quotes_and_backslashes() {
        assert_eq!(json_escape(r#"a"b\c"#), r#"a\"b\\c"#);
    }

    #[test]
    fn json_escape_handles_control_characters() {
        assert_eq!(json_escape("a\nb\tc\rd\u{1}e"), "a\\nb\\tc\\rd\\u0001e");
    }

    #[test]
    fn json_escape_preserves_non_ascii() {
        assert_eq!(json_escape("café 198×"), "café 198×");
    }

    /// A well-formed OFS disk: a file plus two dirs at the root.
    fn adf_good_disk() -> Vec<u8> {
        let mut v = adf::Volume::new("MyGame", adf::FileSystem::Ofs);
        v.add_file("mygame", &[0u8; 2048]).unwrap();
        v.add_dir("c").unwrap();
        v.add_dir("s").unwrap();
        v.build().unwrap()
    }

    #[test]
    fn adf_command_rejects_missing_args() {
        assert_eq!(adf_command(&[]), ExitCode::from(exit::USAGE));
        assert_eq!(
            adf_command(&["master".to_owned()]),
            ExitCode::from(exit::USAGE)
        );
    }

    #[test]
    fn adf_read_verbs_need_a_disk() {
        assert_eq!(
            adf_command(&["verify".to_owned()]),
            ExitCode::from(exit::USAGE)
        );
        assert_eq!(
            adf_command(&["info".to_owned()]),
            ExitCode::from(exit::USAGE)
        );
    }

    #[test]
    fn adf_bad_format_value_is_a_usage_error() {
        assert_eq!(
            adf_command(&[
                "verify".to_owned(),
                "d.adf".to_owned(),
                "--format".to_owned(),
                "yaml".to_owned(),
            ]),
            ExitCode::from(exit::USAGE)
        );
    }

    #[test]
    fn adf_verify_accepts_good_and_rejects_corrupt() {
        assert_eq!(
            adf_run_verify(&adf_good_disk(), "good.adf", AdfFormat::Text),
            ExitCode::SUCCESS
        );
        let mut img = adf_good_disk();
        img[500] ^= 0xff; // flip a boot-block byte -> boot checksum fails
        assert_eq!(
            adf_run_verify(&img, "bad.adf", AdfFormat::Text),
            ExitCode::from(exit::CHECK_FAILED)
        );
        assert_eq!(
            adf_run_verify(&[0u8; 16], "nope.bin", AdfFormat::Text),
            ExitCode::from(exit::CHECK_FAILED)
        );
    }

    #[test]
    fn adf_info_reads_a_good_disk() {
        assert_eq!(
            adf_run_info(&adf_good_disk(), "good.adf", AdfFormat::Json, false),
            ExitCode::SUCCESS
        );
    }

    #[test]
    fn adf_entries_sort_by_name() {
        let e = |name: &str| adf::Entry {
            name: name.to_owned(),
            kind: adf::EntryKind::File,
            size: 0,
        };
        let sorted = adf_sorted_entries(vec![e("s"), e("c"), e("mygame")]);
        let names: Vec<&str> = sorted.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["c", "mygame", "s"]);
    }

    #[test]
    fn adf_info_json_shape() {
        let entries = vec![
            adf::Entry {
                name: "c".to_owned(),
                kind: adf::EntryKind::Directory,
                size: 0,
            },
            adf::Entry {
                name: "mygame".to_owned(),
                kind: adf::EntryKind::File,
                size: 51234,
            },
        ];
        assert_eq!(
            adf_info_json(
                "d.adf",
                901120,
                adf::FileSystem::Ofs,
                "MyGame",
                &entries,
                false
            ),
            "{\"tool\":\"adf\",\"command\":\"info\",\"input\":\"d.adf\",\"filesystem\":\"ofs\",\"label\":\"MyGame\",\"bytes\":901120,\"entries\":[{\"name\":\"c\",\"kind\":\"dir\",\"size\":0},{\"name\":\"mygame\",\"kind\":\"file\",\"size\":51234}]}"
        );
    }

    #[test]
    fn adf_verify_and_master_lines_match_the_standalone() {
        assert_eq!(
            adf_verify_json("d.adf", adf::FileSystem::Ffs, "MyGame"),
            "{\"tool\":\"adf\",\"command\":\"verify\",\"input\":\"d.adf\",\"filesystem\":\"ffs\",\"label\":\"MyGame\",\"result\":\"ok\"}"
        );
        assert_eq!(
            adf_master_text(
                "flock.adf",
                901120,
                "Flock",
                "flock",
                adf::FileSystem::Ofs,
                51234
            ),
            "flock.adf: 880K OFS disk \"Flock\", flock (51234 bytes)"
        );
        assert_eq!(
            adf_master_json(
                "flock.adf",
                901120,
                "Flock",
                "flock",
                adf::FileSystem::Ofs,
                51234
            ),
            "{\"tool\":\"adf\",\"output\":\"flock.adf\",\"volume\":\"Flock\",\"file\":\"flock\",\"filesystem\":\"ofs\",\"bytes\":901120,\"exe_bytes\":51234}"
        );
    }

    #[test]
    fn adf_parse_add_maps_host_to_dest() {
        assert_eq!(
            parse_amiga_add("mygame").unwrap(),
            ("mygame".to_owned(), "mygame".to_owned())
        );
        assert_eq!(
            parse_amiga_add("boot.exe=c/boot").unwrap(),
            ("boot.exe".to_owned(), "c/boot".to_owned())
        );
        assert_eq!(
            parse_amiga_add("logo.iff=art/").unwrap(),
            ("logo.iff".to_owned(), "art/logo.iff".to_owned())
        );
        assert!(parse_amiga_add("=dest").is_err());
        assert!(parse_amiga_add("host=").is_err());
    }

    #[test]
    fn adf_default_label_capitalises_the_stem() {
        assert_eq!(default_amiga_label("game.adf"), "Game");
        assert_eq!(default_amiga_label("path/to/cool.adf"), "Cool");
    }

    #[test]
    fn adf_assemble_builds_a_verifiable_disk() {
        let img = adf_assemble_volume(
            "MyGame",
            adf::FileSystem::Ofs,
            adf::DD,
            true,
            &["data".to_owned()],
            &[
                ("mygame".to_owned(), vec![0u8; 1024]),
                ("readme".to_owned(), b"hi".to_vec()),
            ],
            &[],
            Some("mygame"),
        )
        .unwrap();
        let disk = adf::Disk::open(&img).unwrap();
        disk.verify().unwrap();
        let names: Vec<String> = disk.list("").unwrap().into_iter().map(|e| e.name).collect();
        assert!(names.contains(&"mygame".to_owned()));
        assert!(names.contains(&"data".to_owned()));
        assert!(names.contains(&"s".to_owned()));
        assert_eq!(disk.read("s/startup-sequence").unwrap(), b"mygame\n");
    }

    #[test]
    fn adf_assemble_empty_disk_is_valid() {
        let img = adf_assemble_volume(
            "Blank",
            adf::FileSystem::Ofs,
            adf::DD,
            false,
            &[],
            &[],
            &[],
            None,
        )
        .unwrap();
        let disk = adf::Disk::open(&img).unwrap();
        disk.verify().unwrap();
        assert_eq!(disk.label(), "Blank");
        assert!(disk.list("").unwrap().is_empty());
    }

    #[test]
    fn adf_protection_letters_are_encoded_active_low() {
        assert_eq!(adf_parse_protection("rwed").unwrap(), 0x00);
        assert_eq!(adf_parse_protection("e").unwrap(), 0x0d);
        assert_eq!(adf_parse_protection("").unwrap(), 0x0f);
        assert!(adf_parse_protection("x").is_err());
        assert!(adf_parse_protection("rr").is_err());
    }

    #[test]
    fn adf_file_protection_must_name_one_added_destination_once() {
        let adds = vec![("host".to_owned(), "c/program".to_owned())];
        assert!(adf_validate_protections(&adds, &[("c/program".to_owned(), 0)]).is_ok());
        assert!(adf_validate_protections(&adds, &[("program".to_owned(), 0)]).is_err());
        assert!(
            adf_validate_protections(
                &adds,
                &[("c/program".to_owned(), 0), ("c/program".to_owned(), 1)]
            )
            .is_err()
        );
    }

    #[test]
    fn adf_default_master_remains_byte_identical_to_the_library_helper() {
        let expected = adf::master_fs(b"hunk", "program", "Disk", adf::FileSystem::Ofs).unwrap();
        assert_eq!(
            adf_assemble_master(
                b"hunk",
                "program",
                "Disk",
                adf::FileSystem::Ofs,
                adf::DD,
                0,
                None
            )
            .unwrap(),
            expected
        );
    }

    #[test]
    fn adf_assemble_writes_requested_file_protection() {
        let img = adf_assemble_volume(
            "Protected",
            adf::FileSystem::Ofs,
            adf::DD,
            false,
            &[],
            &[("program".to_owned(), b"code".to_vec())],
            &[("program".to_owned(), adf_parse_protection("e").unwrap())],
            None,
        )
        .unwrap();
        let evidence = adf::Disk::open(&img).unwrap().inspect("program").unwrap();
        let header = evidence.components.last().unwrap().header_block as usize;
        assert_eq!(
            u32::from_be_bytes(
                img[header * 512 + 320..header * 512 + 324]
                    .try_into()
                    .unwrap()
            ),
            0x0d
        );
    }

    #[test]
    fn adf_create_needs_an_output_path() {
        assert_eq!(
            adf_command(&["create".to_owned()]),
            ExitCode::from(exit::USAGE)
        );
    }

    #[test]
    fn adf_create_output_shapes() {
        assert_eq!(
            adf_create_json("game.adf", 901120, adf::FileSystem::Ofs, "Game", true, 3, 2),
            "{\"tool\":\"adf\",\"command\":\"create\",\"output\":\"game.adf\",\"filesystem\":\"ofs\",\"label\":\"Game\",\"bootable\":true,\"files\":3,\"dirs\":2,\"bytes\":901120}"
        );
        assert_eq!(
            adf_create_text("d.adf", 901120, adf::FileSystem::Ffs, "D", false, 1, 0),
            "d.adf: created — 880K FFS \"D\", 1 file, 0 dirs"
        );
    }

    #[test]
    fn matte_parses_hex_with_and_without_hash() {
        assert_eq!(parse_matte("ff8001"), Ok([0xff, 0x80, 0x01]));
        assert_eq!(parse_matte("#102030"), Ok([0x10, 0x20, 0x30]));
        assert!(parse_matte("ff80").is_err());
        assert!(parse_matte("zzzzzz").is_err());
        assert!(parse_matte("ff80011").is_err());
    }

    #[test]
    fn default_output_uses_stem_and_format_extension() {
        assert_eq!(
            default_output("art/in.png", Format::Koala),
            PathBuf::from("in.koa")
        );
        assert_eq!(default_output("x.png", Format::Scr), PathBuf::from("x.scr"));
        assert_eq!(
            default_output("x.png", Format::ArtStudio),
            PathBuf::from("x.art")
        );
        assert_eq!(
            default_output("x.png", Format::Ilbm),
            PathBuf::from("x.iff")
        );
    }

    #[test]
    fn exit_codes_follow_the_documented_map() {
        let entry = |ok: bool, kind: Option<&'static str>| FileEntry {
            input: "i".to_owned(),
            ok,
            outputs: Vec::new(),
            error: kind.map(|k| (k, "m".to_owned())),
            warnings: Vec::new(),
            quality: None,
        };
        assert_eq!(exit_code(&[entry(true, None)]), 0);
        assert_eq!(exit_code(&[entry(false, Some("decode"))]), 3);
        assert_eq!(exit_code(&[entry(false, Some("convert"))]), 4);
        assert_eq!(exit_code(&[entry(false, Some("io"))]), 5);
        assert_eq!(
            exit_code(&[entry(true, None), entry(false, Some("decode"))]),
            6
        );
        // All-failed mixed kinds: IO wins over convert; decode-only is 3.
        assert_eq!(
            exit_code(&[entry(false, Some("decode")), entry(false, Some("io"))]),
            5
        );
        assert_eq!(
            exit_code(&[entry(false, Some("decode")), entry(false, Some("convert"))]),
            4
        );
    }
}
