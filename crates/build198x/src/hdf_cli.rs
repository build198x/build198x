//! Host-file ingestion and CLI policy for the bounded Format198x HDF writer.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use format198x_commodore_amiga_hdf::{Error, IMAGE_SIZE, Volume};

use crate::{
    AdfFormat, adf_take_format, default_amiga_label, exit, json_escape, parse_amiga_add,
    write_atomic_with_replace,
};

const USAGE: &str = "build198x hdf create <out.hdf> [options]\n\n\
    Write a 2 MiB Amiga hard disk with one classic FFS data partition (DH1).\n\n\
    \x20 --label <name>          Volume label (defaults to the output stem)\n\
    \x20 --add <host>[=<guest>]  Add a file or directory tree. Repeat as needed.\n\
    \x20                         Defaults to the host basename. End the guest\n\
    \x20                         path with / to place that basename inside it.\n\
    \x20 --mkdir <guest>        Add an empty guest directory. Repeat as needed.\n\
    \x20 --force                Replace an existing output\n\
    \x20 --format <text|json>   Report format (default text)";

enum Entry {
    Add { host: String, guest: String },
    Dir(String),
}

struct Options {
    output: String,
    label: String,
    entries: Vec<Entry>,
    force: bool,
    format: AdfFormat,
}

pub(super) fn command(args: &[String]) -> ExitCode {
    let outcome = match args.split_first() {
        Some((verb, rest)) if verb == "create" => {
            if rest
                .iter()
                .any(|arg| matches!(arg.as_str(), "-h" | "--help"))
            {
                print_help();
                return ExitCode::SUCCESS;
            }
            parse(rest)
                .map_err(|msg| (exit::USAGE, msg))
                .and_then(create)
        }
        Some((verb, _)) if matches!(verb.as_str(), "-h" | "--help" | "help") => {
            print_help();
            return ExitCode::SUCCESS;
        }
        Some((verb, _)) => Err((exit::USAGE, format!("unknown verb `{verb}`"))),
        None => Err((exit::USAGE, "expected `create`".to_owned())),
    };

    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, msg)) => {
            eprintln!("build198x hdf: {msg}");
            if code == exit::USAGE {
                eprintln!("See `build198x hdf --help`.");
            }
            ExitCode::from(code)
        }
    }
}

fn print_help() {
    println!("{USAGE}\n\n{}", exit::POINTER);
}

fn parse(args: &[String]) -> Result<Options, String> {
    let (format, rest) = adf_take_format(args)?;
    let mut args = rest.into_iter();
    let mut output = None;
    let mut label = None;
    let mut entries = Vec::new();
    let mut force = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--label" => label = Some(args.next().ok_or("--label needs a name")?),
            "--mkdir" => entries.push(Entry::Dir(args.next().ok_or("--mkdir needs a guest path")?)),
            "--add" => {
                let spec = args.next().ok_or("--add needs a host file or directory")?;
                if spec.is_empty() {
                    return Err("--add needs a host file or directory".to_owned());
                }
                let (host, guest) = parse_amiga_add(&spec)?;
                entries.push(Entry::Add { host, guest });
            }
            "--force" => force = true,
            flag if flag.starts_with('-') => return Err(format!("unknown flag `{flag}`")),
            _ if output.is_some() => return Err("more than one output path given".to_owned()),
            _ => output = Some(arg),
        }
    }
    let output = output.ok_or("no output path given (<out.hdf>)")?;
    let label = label.unwrap_or_else(|| default_amiga_label(&output));
    Ok(Options {
        output,
        label,
        entries,
        force,
        format,
    })
}

type Failure = (u8, String);

fn create(options: Options) -> Result<(), Failure> {
    let out = Path::new(&options.output);
    let destination = Destination::new(out, options.force)?;
    let mut volume = Volume::new(&options.label);
    let mut remaining = IMAGE_SIZE;
    for entry in options.entries {
        match entry {
            Entry::Add { host, guest } => {
                let host = Path::new(&host);
                destination.check_source(host)?;
                add_host(&mut volume, host, &guest, &mut remaining)?;
            }
            Entry::Dir(guest) => {
                volume.add_dir(&guest).map_err(volume_error)?;
            }
        }
    }

    let bytes = volume.build().map_err(volume_error)?;
    write_atomic_with_replace(out, &bytes, options.force).map_err(|msg| (exit::OUTPUT, msg))?;

    match options.format {
        AdfFormat::Text => println!(
            "{}: 2 MiB RDB/FFS data disk, volume {}",
            options.output, options.label
        ),
        AdfFormat::Json => println!(
            "{{\"tool_version\":\"{}\",\"output\":\"{}\",\"label\":\"{}\",\"filesystem\":\"ffs\",\"bytes\":{}}}",
            env!("CARGO_PKG_VERSION"),
            json_escape(&options.output),
            json_escape(&options.label),
            bytes.len()
        ),
    }
    Ok(())
}

struct Destination {
    path: PathBuf,
    existing: Option<PathBuf>,
}

impl Destination {
    fn new(path: &Path, force: bool) -> Result<Self, Failure> {
        let name = path.file_name().ok_or_else(|| {
            (
                exit::OUTPUT,
                format!("{} needs a file name", path.display()),
            )
        })?;
        if !force && path.symlink_metadata().is_ok() {
            return Err((
                exit::OUTPUT,
                format!("{} exists (pass --force to replace it)", path.display()),
            ));
        }
        let directory = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let directory = directory.canonicalize().map_err(|e| {
            (
                exit::OUTPUT,
                format!("cannot write {}: {e}", path.display()),
            )
        })?;
        Ok(Self {
            path: directory.join(name),
            existing: path.canonicalize().ok(),
        })
    }

    fn check_source(&self, host: &Path) -> Result<(), Failure> {
        let source = host.canonicalize().map_err(|e| input_error(host, &e))?;
        // Also reject an output inside an input directory. Otherwise a second
        // run with --force could ingest the image it was about to replace.
        if self.path.starts_with(&source)
            || self
                .existing
                .as_ref()
                .is_some_and(|p| p.starts_with(&source))
        {
            return Err((
                exit::OUTPUT,
                format!(
                    "{} is an input or lies inside {}; choose another output",
                    self.path.display(),
                    host.display()
                ),
            ));
        }
        Ok(())
    }
}

fn add_host(
    volume: &mut Volume,
    host: &Path,
    guest: &str,
    remaining: &mut usize,
) -> Result<(), Failure> {
    let file_type = host
        .symlink_metadata()
        .map_err(|e| input_error(host, &e))?
        .file_type();
    if file_type.is_dir() {
        volume.add_dir(guest).map_err(volume_error)?;
        let mut entries = fs::read_dir(host)
            .and_then(|entries| entries.collect::<Result<Vec<_>, _>>())
            .map_err(|e| input_error(host, &e))?;
        entries.sort_unstable_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let name = entry.file_name();
            let name = name.to_str().ok_or_else(|| {
                (
                    exit::USAGE,
                    format!("{} has a non-UTF-8 name", entry.path().display()),
                )
            })?;
            add_host(volume, &entry.path(), &format!("{guest}/{name}"), remaining)?;
        }
    } else if file_type.is_file() {
        // Read at most one byte beyond the whole disk budget, even if a source
        // file is sparse or grows while the CLI is reading it.
        let mut bytes = Vec::new();
        File::open(host)
            .and_then(|file| file.take((*remaining + 1) as u64).read_to_end(&mut bytes))
            .map_err(|e| input_error(host, &e))?;
        if bytes.len() > *remaining {
            return Err((
                exit::BUILD,
                format!("{} exceeds the remaining HDF data capacity", host.display()),
            ));
        }
        *remaining -= bytes.len();
        volume.add_file(guest, &bytes).map_err(volume_error)?;
    } else {
        return Err((
            exit::INPUT,
            format!("{} is not a regular file or directory", host.display()),
        ));
    }
    Ok(())
}

fn input_error(host: &Path, error: &std::io::Error) -> Failure {
    (
        exit::INPUT,
        format!("cannot read {}: {error}", host.display()),
    )
}

fn volume_error(error: Error) -> Failure {
    let code = match error {
        Error::InvalidName { .. } | Error::BadPath { .. } => exit::USAGE,
        Error::DiskFull { .. } | Error::InvalidVolume { .. } => exit::BUILD,
    };
    (code, error.to_string())
}
