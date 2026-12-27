//! File I/O and the JSON report for the tiles command.

use std::fmt::Write as _;
use std::fs;
use std::io::{self, Cursor, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime};

mod decode;

use build198x::convert::normalise::MAX_PIXELS;
use build198x::tiles::{
    self, Asset, AssetKind, BlockReport, ErrorKind, Input, InputKind, NativeTiles, Output, Project,
    Refusal, Region, Report, SpriteReport,
};
use image::{ImageFormat, ImageReader, RgbaImage};

use crate::{aliases_input, exit, hex_colour, json_escape};

const REPORT: &str = "report.json";

struct Options<'a> {
    machine: &'a str,
    palettes: &'a str,
    name: &'a str,
    directory: &'a Path,
    force: bool,
    preview: Option<&'a Path>,
    watch: bool,
    inputs: Vec<(&'a str, SourceKind<'a>)>,
    sprite_size: (u32, u32),
    block_size: Option<(u32, u32)>,
}

#[derive(Clone, Copy)]
enum SourceKind<'a> {
    Background(InputKind<'a>),
    Blocks(&'a str),
    Sprites,
    Front(&'a str),
    Recolour(&'a str, u8),
}

pub(super) fn command(args: &[String]) -> ExitCode {
    let decoding = args.first().is_some_and(|arg| arg == "decode");
    let usage = || if decoding { decode::usage() } else { usage() };
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!("{}", usage());
        return ExitCode::SUCCESS;
    }

    let result = if decoding {
        decode::run(&args[1..])
    } else {
        parse(args)
            .map_err(|message| (exit::USAGE, message))
            .and_then(run)
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, message)) => {
            eprintln!("build198x tiles: {message}");
            if code == exit::USAGE {
                eprintln!("\n{}", usage());
            }
            ExitCode::from(code)
        }
    }
}

fn parse(args: &[String]) -> Result<Options<'_>, String> {
    let mut machine = None;
    let mut palettes = None;
    let mut name = None;
    let mut directory = None;
    let mut force = false;
    let mut watch = false;
    let mut preview = None;
    let mut sprite_size = None;
    let mut block_size = None;
    let mut inputs: Vec<(&str, SourceKind<'_>)> = Vec::new();
    let mut screen = None;
    let mut args = args.iter().map(String::as_str);
    while let Some(flag) = args.next() {
        if flag == "--force" {
            force = true;
            continue;
        }
        if flag == "--watch" {
            watch = true;
            continue;
        }
        let set = match flag {
            "--machine" => Some(&mut machine),
            "--palettes" => Some(&mut palettes),
            "--name" => Some(&mut name),
            "--preview" => Some(&mut preview),
            "-o" => Some(&mut directory),
            "--sprite-size" => Some(&mut sprite_size),
            "--block-size" => Some(&mut block_size),
            "--font" | "--screen" | "--blocks" | "--sprites" | "--front" | "--recolour" => None,
            _ => return Err(format!("unknown argument {flag:?}")),
        };
        let value = args.next().ok_or_else(|| format!("{flag} needs a value"))?;
        if let Some(set) = set {
            if set.replace(value).is_some() {
                return Err(format!("{flag} may only be set once"));
            }
        } else {
            let input = match flag {
                "--font" => {
                    let (path, chars) = font_arg(value)?;
                    (path, SourceKind::Background(InputKind::Font(chars)))
                }
                "--sprites" => (value, SourceKind::Sprites),
                "--blocks" => (value, SourceKind::Blocks(image_stem(value)?)),
                "--front" | "--recolour" => {
                    let screen = screen
                        .ok_or_else(|| format!("{flag} must follow the --screen it marks"))?;
                    if flag == "--front" {
                        (value, SourceKind::Front(screen))
                    } else {
                        let (path, palette) = recolour_arg(value)?;
                        (path, SourceKind::Recolour(screen, palette))
                    }
                }
                _ => {
                    let stem = image_stem(value)?;
                    screen = Some(stem);
                    (value, SourceKind::Background(InputKind::Screen(stem)))
                }
            };
            inputs.push(input);
        }
    }
    let machine = machine.ok_or("--machine is required")?;
    if !tiles::supports(machine) {
        return Err(format!("unsupported tile machine {machine:?}"));
    }
    if inputs.is_empty() {
        return Err(
            "give at least one --font or --screen, or a --blocks or --sprites sheet".into(),
        );
    }
    let preview = preview.map(Path::new);
    if preview.is_some_and(|path| {
        !path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
    }) {
        return Err("--preview needs a .png output path".into());
    }
    Ok(Options {
        machine,
        palettes: palettes.ok_or("--palettes is required")?,
        name: name.ok_or("--name is required")?,
        directory: Path::new(directory.ok_or("-o is required")?),
        force,
        preview,
        watch,
        inputs,
        sprite_size: sprite_size.map_or(Ok((8, 8)), |value| image_size("--sprite-size", value))?,
        block_size: block_size
            .map(|value| image_size("--block-size", value))
            .transpose()?,
    })
}

fn font_arg(value: &str) -> Result<(&str, &str), String> {
    // Skip a drive prefix when looking for the image/characters separator.
    let start = if value.as_bytes().get(1) == Some(&b':')
        && matches!(value.as_bytes().get(2), Some(b'/' | b'\\'))
    {
        2
    } else {
        0
    };
    let separator = value[start..]
        .find(':')
        .map(|i| i + start)
        .ok_or("--font needs <png>:<chars>")?;
    let (path, chars) = value.split_at(separator);
    let chars = &chars[1..];
    if path.is_empty() || chars.is_empty() {
        return Err("--font needs <png>:<chars>".into());
    }
    Ok((path, chars))
}

fn recolour_arg(value: &str) -> Result<(&str, u8), String> {
    value
        .split_once(':')
        .and_then(|(slot, path)| {
            let palette = slot.strip_prefix("bg")?.parse().ok()?;
            (!path.is_empty()).then_some((path, palette))
        })
        .ok_or_else(|| "--recolour needs <palette>:<png>, such as bg0:dark.png".into())
}

fn image_stem(path: &str) -> Result<&str, String> {
    Path::new(path)
        .file_stem()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("expected a named PNG, got {path:?}"))
}

fn image_size(flag: &str, value: &str) -> Result<(u32, u32), String> {
    value
        .split_once(['x', 'X'])
        .and_then(|(width, height)| Some((width.parse().ok()?, height.parse().ok()?)))
        .ok_or_else(|| format!("{flag} needs a size in WxH form"))
}

fn run(options: Options<'_>) -> Result<(), (u8, String)> {
    let input_paths: Vec<_> = std::iter::once(options.palettes)
        .chain(options.inputs.iter().map(|&(path, _)| path))
        .collect();
    if !options.watch {
        return convert_once(&options, &input_paths, options.force);
    }

    let snapshot = || {
        input_paths
            .iter()
            .map(|path| stamp(path))
            .collect::<Vec<_>>()
    };
    let mut previous = snapshot();
    let mut installed = false;
    loop {
        match convert_once(&options, &input_paths, installed || options.force) {
            Ok(()) => installed = true,
            Err(error) if !installed && error.0 != exit::INPUT && error.0 != exit::BUILD => {
                return Err(error);
            }
            Err((_, message)) => eprintln!("build198x tiles: {message}"),
        }
        loop {
            std::thread::sleep(Duration::from_millis(250));
            let current = snapshot();
            if current != previous {
                previous = current;
                break;
            }
        }
    }
}

fn stamp(path: &str) -> Option<(Option<SystemTime>, u64)> {
    let metadata = fs::metadata(path).ok()?;
    Some((metadata.modified().ok(), metadata.len()))
}

fn convert_once(
    options: &Options<'_>,
    input_paths: &[&str],
    force: bool,
) -> Result<(), (u8, String)> {
    let fail = |refusal| report_failure(options, input_paths, refusal);
    let read_failure = |source: &str, reason| {
        fail(Refusal {
            kind: ErrorKind::Input,
            source: source.into(),
            reason,
            pixel: None,
            region: None,
            nearest: None,
        })
    };
    let palettes = fs::read_to_string(options.palettes)
        .map_err(|error| read_failure(options.palettes, error.to_string()))?;
    let images: Vec<_> = options
        .inputs
        .iter()
        .map(|(path, _)| load_png(path).map_err(|error| read_failure(path, error)))
        .collect::<Result<_, _>>()?;
    let mut inputs = Vec::new();
    let mut assets = Vec::new();
    for (&(source, kind), pixels) in options.inputs.iter().zip(&images) {
        match kind {
            SourceKind::Background(kind) => inputs.push(Input {
                source,
                pixels,
                kind,
            }),
            SourceKind::Blocks(name) => assets.push(Asset {
                source,
                pixels,
                kind: AssetKind::Blocks {
                    name,
                    size: options.block_size,
                },
            }),
            SourceKind::Sprites => assets.push(Asset {
                source,
                pixels,
                kind: AssetKind::Sprites,
            }),
            SourceKind::Front(screen) => assets.push(Asset {
                source,
                pixels,
                kind: AssetKind::Front { screen },
            }),
            SourceKind::Recolour(screen, palette) => assets.push(Asset {
                source,
                pixels,
                kind: AssetKind::Recolour { screen, palette },
            }),
        }
    }
    let project = Project {
        machine: options.machine,
        name: options.name,
        palette_name: options.palettes,
        palettes: &palettes,
        inputs: &inputs,
    };
    let result =
        tiles::convert_with_assets(&project, &assets, options.sprite_size).map_err(fail)?;
    let preview = options
        .preview
        .map(|path| {
            render_preview(options, &images, &result)
                .and_then(|image| png(&image))
                .map(|bytes| (path, bytes))
                .map_err(|message| (exit::BUILD, message))
        })
        .transpose()?;
    let mut converted = result.conversion;
    converted.outputs.push(Output {
        name: REPORT.into(),
        bytes: report_json(&converted.report, &result.blocks, result.sprites.as_ref()).into_bytes(),
    });
    install(
        options.directory,
        &converted.outputs,
        input_paths,
        force,
        preview
            .as_ref()
            .map(|(path, bytes)| (*path, bytes.as_slice())),
    )
    .map_err(|error| (exit::OUTPUT, error))?;
    if let Some(sprites) = result.sprites {
        println!(
            "{} of {} sprite tiles used",
            sprites.tiles_used, sprites.tile_capacity
        );
    }
    println!(
        "{} of {} background tiles used; wrote {}",
        converted.report.background_tiles,
        converted.report.background_capacity,
        options.directory.join(REPORT).display(),
    );
    Ok(())
}

fn report_failure(options: &Options<'_>, inputs: &[&str], refusal: Refusal) -> (u8, String) {
    let code = match refusal.kind {
        ErrorKind::Usage => exit::USAGE,
        ErrorKind::Input => exit::INPUT,
        ErrorKind::Build => exit::BUILD,
    };
    let mut message = refusal.to_string();
    if code != exit::USAGE {
        let report = refusal_json(&refusal);
        let file = Output {
            name: REPORT.into(),
            bytes: report.as_bytes().to_vec(),
        };
        // Keep the report from a prior successful set intact.
        if options.watch || install(options.directory, &[file], inputs, false, None).is_err() {
            message.push('\n');
            message.push_str(report.trim_end());
        }
    }
    (code, message)
}

fn render_preview(
    options: &Options<'_>,
    sources: &[RgbaImage],
    result: &tiles::AssetConversion,
) -> Result<RgbaImage, String> {
    let file = |name| {
        result
            .conversion
            .outputs
            .iter()
            .find(|output| output.name == name)
            .map(|output| output.bytes.as_slice())
            .ok_or_else(|| format!("missing converted output {name}"))
    };
    let native = NativeTiles::read(
        options.machine,
        file(format!("{}.chr", options.name))?,
        file(format!("{}.pal", options.name))?,
    )
    .map_err(|error| error.to_string())?;
    let first_screen = options.inputs.iter().find_map(|(_, kind)| match kind {
        SourceKind::Background(InputKind::Screen(name)) => Some(*name),
        _ => None,
    });
    let first_block =
        options
            .inputs
            .iter()
            .zip(sources)
            .find_map(|((_, kind), image)| match kind {
                SourceKind::Blocks(name) => Some((*name, image.width())),
                _ => None,
            });
    let preview = if let Some(name) = first_screen {
        native.screen(name, file(format!("{name}.nam"))?)
    } else if let (Some((name, width)), Some(block)) = (first_block, result.blocks.first()) {
        native.blocks(
            name,
            file(format!("{name}.blk"))?,
            block.size,
            width / block.size.0,
        )
    } else if let Some(sprites) = &result.sprites {
        native.sprites(sprites, 0)
    } else {
        native.patterns(0)
    };
    preview.map_err(|error| error.to_string())
}

fn png(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut bytes);
    image::ImageEncoder::write_image(
        encoder,
        image.as_raw(),
        image.width(),
        image.height(),
        image::ExtendedColorType::Rgba8,
    )
    .map_err(|error| format!("cannot encode PNG: {error}"))?;
    Ok(bytes)
}

fn load_png(path: &str) -> Result<RgbaImage, String> {
    let bytes = fs::read(path).map_err(|error| format!("cannot read PNG: {error}"))?;
    let reader = || ImageReader::with_format(Cursor::new(&bytes), ImageFormat::Png);
    let decode_error = |error| format!("cannot decode PNG: {error}");
    let (width, height) = reader().into_dimensions().map_err(decode_error)?;
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(format!("PNG is above the {MAX_PIXELS} pixel cap"));
    }
    reader()
        .decode()
        .map(|image| image.to_rgba8())
        .map_err(decode_error)
}

// A fixed staging directory serializes writers sharing an output directory.
// Drop releases it unless a failed rollback needs to retain the backups.
struct Staging {
    path: PathBuf,
    keep: bool,
}

impl Drop for Staging {
    fn drop(&mut self) {
        if !self.keep
            && let Err(error) = fs::remove_dir_all(&self.path)
        {
            eprintln!(
                "build198x tiles: cannot remove {}: {error}",
                self.path.display()
            );
        }
    }
}

fn check_output(path: &Path, inputs: &[&str], force: bool) -> Result<bool, String> {
    if aliases_input(path, inputs) {
        return Err(format!("output {} aliases an input", path.display()));
    }
    match fs::symlink_metadata(path) {
        Ok(metadata) if force && metadata.is_file() => Ok(true),
        Ok(metadata) if metadata.is_file() => {
            Err(format!("{} already exists; use --force", path.display()))
        }
        Ok(_) => Err(format!("{} is not a regular output file", path.display())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("cannot inspect {}: {error}", path.display())),
    }
}

fn make_staging(path: PathBuf) -> Result<Staging, String> {
    fs::create_dir(&path)
        .map_err(|error| format!("cannot stage outputs in {}: {error}", path.display()))?;
    Ok(Staging { path, keep: false })
}

fn stage_preview(path: &Path, bytes: &[u8]) -> Result<Staging, String> {
    let parent = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let id = crate::TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let staging = make_staging(parent.join(format!(
        ".build198x-tiles-preview-{}-{id}",
        std::process::id()
    )))?;
    fs::File::create_new(staging.path.join("preview"))
        .and_then(|mut file| file.write_all(bytes))
        .map_err(|error| format!("cannot stage {}: {error}", path.display()))?;
    Ok(staging)
}

fn install(
    directory: &Path,
    files: &[Output],
    inputs: &[&str],
    force: bool,
    preview: Option<(&Path, &[u8])>,
) -> Result<(), String> {
    fs::create_dir_all(directory)
        .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
    let mut staging = make_staging(directory.join(".build198x-tiles-staging"))?;
    let existing = files
        .iter()
        .map(|file| check_output(&directory.join(&file.name), inputs, force))
        .collect::<Result<Vec<_>, _>>()?;
    let preview = preview
        .map(|(path, bytes)| {
            check_output(path, inputs, force)?;
            stage_preview(path, bytes).map(|stage| (path, stage))
        })
        .transpose()?;
    let new = staging.path.join("new");
    let old = staging.path.join("old");
    for path in [&new, &old] {
        fs::create_dir(path)
            .map_err(|error| format!("cannot create {}: {error}", path.display()))?;
    }
    for (file, &exists) in files.iter().zip(&existing) {
        fs::File::create_new(new.join(&file.name))
            .and_then(|mut staged| staged.write_all(&file.bytes))
            .map_err(|error| format!("cannot stage {}: {error}", file.name))?;
        if exists {
            fs::copy(directory.join(&file.name), old.join(&file.name))
                .map_err(|error| format!("cannot back up {}: {error}", file.name))?;
        }
    }

    let targets = files
        .iter()
        .map(|file| (new.join(&file.name), directory.join(&file.name)));
    let last = preview
        .as_ref()
        .map(|(path, stage)| (stage.path.join("preview"), path.to_path_buf()));
    for (index, (source, path)) in targets.chain(last).enumerate() {
        // With no overwrite permission, install only if the target is still free.
        let installed = if force || index < files.len() {
            fs::rename(&source, &path)
        } else {
            fs::hard_link(&source, &path)
        };
        if let Err(error) = installed {
            let mut message = format!("cannot install {}: {error}", path.display());
            for (previous, &existed) in files[..index].iter().zip(&existing).rev() {
                let target = directory.join(&previous.name);
                let restored = if existed {
                    fs::rename(old.join(&previous.name), &target)
                } else {
                    fs::remove_file(&target)
                };
                if let Err(error) = restored {
                    write!(message, "; cannot restore {}: {error}", target.display())
                        .expect("writing to a String succeeds");
                    staging.keep = true;
                }
            }
            if staging.keep {
                write!(message, "; backups remain in {}", staging.path.display())
                    .expect("writing to a String succeeds");
            }
            return Err(message);
        }
    }
    Ok(())
}

fn geometry(region: Region) -> String {
    format!(
        "{{\"x\": {}, \"y\": {}, \"width\": {}, \"height\": {}}}",
        region.x, region.y, region.width, region.height
    )
}

fn report_json(report: &Report, blocks: &[BlockReport], sprites: Option<&SpriteReport>) -> String {
    let mut out = format!(
        "{{\n  \"machine\": \"{}\",\n  \"interpretation\": \"{}\",\n  \"palettes\": {:?},\n  \"background_tiles\": {},\n  \"background_capacity\": {},\n  \"inputs\": [",
        report.machine,
        report.interpretation,
        report.palettes,
        report.background_tiles,
        report.background_capacity
    );
    for (index, input) in report.inputs.iter().enumerate() {
        if index != 0 {
            out.push(',');
        }
        write!(
            out,
            "\n    {{\"source\": \"{}\", \"kind\": \"{}\", \"cells\": {}, \"added\": {}, \"merged\": {}, \"regions\": [",
            json_escape(&input.source), input.kind, input.cells, input.added, input.merged
        ).expect("writing to a String succeeds");
        for (index, region) in input.regions.iter().enumerate() {
            if index != 0 {
                out.push_str(", ");
            }
            write!(
                out,
                "{{\"region\": {}, \"palette\": {}}}",
                geometry(region.region),
                region.palette
            )
            .expect("writing to a String succeeds");
        }
        out.push_str("]}");
    }
    out.push_str("\n  ],");
    if !blocks.is_empty() {
        out.push_str("\n  \"blocks\": [");
        for (index, block) in blocks.iter().enumerate() {
            if index != 0 {
                out.push(',');
            }
            let (width, height) = block.size;
            let (record_width, record_height) = block.record_size;
            write!(
                out,
                "\n    {{\"name\": \"{}\", \"width\": {width}, \"height\": {height}, \"record_width\": {record_width}, \"record_height\": {record_height}, \"count\": {}, \"records_per_block\": {}}}",
                json_escape(&block.name), block.blocks, block.records_per_block,
            ).expect("writing to a String succeeds");
        }
        out.push_str("\n  ],");
    }
    if let Some(sprites) = sprites {
        write_sprite_report(&mut out, sprites).expect("writing to a String succeeds");
    }
    out.push_str("\n  \"refusals\": []\n}\n");
    out
}

fn write_sprite_report(out: &mut String, report: &SpriteReport) -> std::fmt::Result {
    let (width, height) = report.cell_size;
    write!(
        out,
        "\n  \"sprites\": {{\"width\": {width}, \"height\": {height}, \"pattern_bank\": {}, \"tiles_used\": {}, \"tile_capacity\": {}, \"per_scanline\": {}, \"per_screen\": {}, \"sheets\": [",
        report.pattern_bank,
        report.tiles_used,
        report.tile_capacity,
        report.per_scanline,
        report.per_screen
    )?;
    for (index, sheet) in report.sheets.iter().enumerate() {
        if index != 0 {
            out.push(',');
        }
        write!(
            out,
            "\n    {{\"source\": \"{}\", \"added_tiles\": {}, \"merged_tiles\": {}, \"cells\": [",
            json_escape(&sheet.source),
            sheet.added_tiles,
            sheet.merged_tiles,
        )?;
        for (index, cell) in sheet.cells.iter().enumerate() {
            if index != 0 {
                out.push_str(", ");
            }
            write!(
                out,
                "{{\"region\": {}, \"tile\": {}, \"palette\": {}, \"flip_horizontal\": {}, \"flip_vertical\": {}}}",
                geometry(cell.region),
                cell.tile,
                cell.palette,
                cell.flip_horizontal,
                cell.flip_vertical,
            )?;
        }
        out.push_str("]}");
    }
    out.push_str("\n  ]},");
    Ok(())
}

fn refusal_json(refusal: &Refusal) -> String {
    let mut output = format!(
        "    {{\"source\": \"{}\", \"reason\": \"{}\"",
        json_escape(&refusal.source),
        json_escape(&refusal.reason)
    );
    if let Some((x, y)) = refusal.pixel {
        write!(output, ", \"pixel\": {{\"x\": {x}, \"y\": {y}}}")
            .expect("writing to a String succeeds");
    }
    if let Some(region) = refusal.region {
        write!(output, ", \"region\": {}", geometry(region)).expect("writing to a String succeeds");
    }
    if let Some(nearest) = refusal.nearest {
        write!(
            output,
            ", \"nearest\": {{\"palette\": {}, \"colour\": {}, \"rgb\": \"#{}\"}}",
            nearest.palette,
            nearest.colour,
            hex_colour(nearest.rgb)
        )
        .expect("writing to a String succeeds");
    }
    format!("{{\n  \"refusals\": [\n{output}}}\n  ]\n}}\n")
}

fn usage() -> String {
    format!(
        "usage: build198x tiles --machine nintendo-nes|sega-master-system --palettes <file>\n\
         \x20      [--font <png>:<chars>]... [--screen <png> [--front <png>] [--recolour <palette>:<png>]]...\n\
         \x20      [--blocks <png>]... [--block-size WxH]\n\
         \x20      [--sprites <png>]... [--sprite-size 8x8|8x16] -o <dir> --name <name>\n\
         \x20      [--preview <path.png>] [--watch] [--force]\n\
         \x20  or: {}\n\n\
         Give at least one image. Each image flag can be repeated.\n\
         Fonts use one 8x8 cell per character in reading order.\n\
         Sprite sheets use 8x8 cells by default. Alpha must be 0 or 255.\n\
\n\
         nintendo-nes:\n\
         \x20 Screens are 256x240. Blocks are multiples of 16x16, each with its own palette.\n\
         \x20 Declare bg0-bg3 and sp0-sp3 as four NES colour numbers, all with the same backdrop.\n\
         \x20 Pixels must match the declared colours under the emu198x-v1 palette.\n\
         sega-master-system:\n\
         \x20 Screens are 256x192. Blocks are multiples of 8x8.\n\
         \x20 Declare bg0 and bg1 as sixteen colour RAM bytes. Sprites use bg1.\n\
         \x20 Red, green and blue must each be 0, 85, 170 or 255.\n\
         \x20 --front marks the tiles of the screen before it that stand in front of sprites.\n\
         \x20 --recolour shows marked tiles in a palette other than the one they are drawn in.\n\
         \x20 Masks are the size of the screen, white where marked and black elsewhere.\n\n\
         Outputs are .chr, .nam, .blk, .pal, .inc and report.json.\n\
         Preview renders the first screen, block sheet, sprite sheet or the background pattern bank, in that order.\n\
         Watch rebuilds on input changes and keeps the last good outputs on refusal.\n\
         Use --force to replace existing files on the first build. Stop watching with Ctrl+C.\n\n{}",
        decode::USAGE,
        exit::POINTER
    )
}
