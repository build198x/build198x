//! File I/O and the JSON report for the tiles command.

use std::fmt::Write as _;
use std::fs;
use std::io::{self, Cursor, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use build198x::convert::normalise::MAX_PIXELS;
use build198x::tiles::{
    self, ErrorKind, Input, InputKind, Output, Project, Refusal, Region, Report,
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
    inputs: Vec<(&'a str, InputKind<'a>)>,
}

pub(super) fn command(args: &[String]) -> ExitCode {
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!("{}", usage());
        return ExitCode::SUCCESS;
    }

    match parse(args)
        .map_err(|message| (exit::USAGE, message))
        .and_then(run)
    {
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
    let mut inputs = Vec::new();
    let mut args = args.iter().map(String::as_str);
    while let Some(flag) = args.next() {
        if flag == "--force" {
            force = true;
            continue;
        }
        let set = match flag {
            "--machine" => Some(&mut machine),
            "--palettes" => Some(&mut palettes),
            "--name" => Some(&mut name),
            "-o" => Some(&mut directory),
            "--font" | "--screen" => None,
            _ => return Err(format!("unknown argument {flag:?}")),
        };
        let value = args.next().ok_or_else(|| format!("{flag} needs a value"))?;
        if let Some(set) = set {
            if set.replace(value).is_some() {
                return Err(format!("{flag} may only be set once"));
            }
        } else if flag == "--font" {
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
            inputs.push((path, InputKind::Font(chars)));
        } else {
            let stem = Path::new(value)
                .file_stem()
                .and_then(|name| name.to_str())
                .ok_or("--screen needs a named PNG")?;
            inputs.push((value, InputKind::Screen(stem)));
        }
    }
    let machine = machine.ok_or("--machine is required")?;
    if machine != mediaspec198x::nintendo_nes::MACHINE.id {
        return Err(format!("unsupported tile machine {machine:?}"));
    }
    if inputs.is_empty() {
        return Err("give at least one --font or --screen".into());
    }
    Ok(Options {
        machine,
        palettes: palettes.ok_or("--palettes is required")?,
        name: name.ok_or("--name is required")?,
        directory: Path::new(directory.ok_or("-o is required")?),
        force,
        inputs,
    })
}

fn run(options: Options<'_>) -> Result<(), (u8, String)> {
    let input_paths: Vec<_> = std::iter::once(options.palettes)
        .chain(options.inputs.iter().map(|&(path, _)| path))
        .collect();
    let fail = |refusal| report_failure(&options, &input_paths, refusal);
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
    let inputs: Vec<_> = options
        .inputs
        .iter()
        .zip(&images)
        .map(|(&(source, kind), pixels)| Input {
            source,
            pixels,
            kind,
        })
        .collect();
    let project = Project {
        machine: options.machine,
        name: options.name,
        palette_name: options.palettes,
        palettes: &palettes,
        inputs: &inputs,
    };
    let mut converted = tiles::convert(&project).map_err(fail)?;
    converted.outputs.push(Output {
        name: REPORT.into(),
        bytes: report_json(&converted.report).into_bytes(),
    });
    install(
        options.directory,
        &converted.outputs,
        &input_paths,
        options.force,
    )
    .map_err(|error| (exit::OUTPUT, error))?;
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
        if install(options.directory, &[file], inputs, false).is_err() {
            message.push('\n');
            message.push_str(report.trim_end());
        }
    }
    (code, message)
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

fn install(directory: &Path, files: &[Output], inputs: &[&str], force: bool) -> Result<(), String> {
    fs::create_dir_all(directory)
        .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
    let staging = directory.join(".build198x-tiles-staging");
    fs::create_dir(&staging)
        .map_err(|error| format!("cannot stage outputs in {}: {error}", staging.display()))?;
    let mut staging = Staging {
        path: staging,
        keep: false,
    };

    let mut existing = Vec::with_capacity(files.len());
    for file in files {
        let path = directory.join(&file.name);
        if aliases_input(&path, inputs) {
            return Err(format!("output {} aliases an input", path.display()));
        }
        let exists = match fs::symlink_metadata(&path) {
            Ok(metadata) if force && metadata.is_file() => true,
            Ok(metadata) if metadata.is_file() => {
                return Err(format!("{} already exists; use --force", path.display()));
            }
            Ok(_) => return Err(format!("{} is not a regular output file", path.display())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(format!("cannot inspect {}: {error}", path.display())),
        };
        existing.push(exists);
    }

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

    for (index, file) in files.iter().enumerate() {
        let path = directory.join(&file.name);
        if let Err(error) = fs::rename(new.join(&file.name), &path) {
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

fn report_json(report: &Report) -> String {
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
    out.push_str("\n  ],\n  \"refusals\": []\n}\n");
    out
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
        "usage: build198x tiles --machine nintendo-nes --palettes <file>\n\
         \x20      [--font <png>:<chars>]... [--screen <png>]... -o <dir> --name <name> [--force]\n\n\
         Convert opaque PNGs into one shared NES background tile bank.\n\
         Fonts use one 8x8 cell per character. Screens are 256x240 pixels.\n\
         Palettes declare bg0-bg3 and sp0-sp3, with the same backdrop in each.\n\
         Outputs are .chr, .nam, .pal, .inc and report.json.\n\n{}",
        exit::POINTER
    )
}
