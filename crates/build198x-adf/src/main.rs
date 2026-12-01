//! `build198x-adf` — master, verify, and inspect bootable Amiga ADF floppies.
//! The standalone twin of `build198x adf`: the same operations over the same
//! [`format198x_commodore_amiga_adf`] library, packaged as a lean ADF-only tool
//! with no pipeline dependencies.
//!
//! ```text
//! build198x-adf <exe> -o <out.adf> [--volume <label>] [--name <file>] [--ffs] [--hd] [--force]  # master (shorthand)
//! build198x-adf master <exe> -o <out.adf> [flags]                              # master, explicit
//! build198x-adf create <out.adf> [--add host=dest]... [--mkdir dir]... [flags]  # general volume builder
//! build198x-adf verify <disk.adf>                                              # integrity check
//! build198x-adf info   <disk.adf> [--recursive]                                # label, fs, contents
//! build198x-adf extract <disk.adf> <amiga-path> -o <host-path> [--force]       # copy one file out
//! build198x-adf manifest <disk.adf>                                             # canonical provenance JSON
//! build198x-adf mutate <disk.adf> <mutation> -o <out.adf>                        # negative-test fixture
//! ```
//!
//! Output is human-readable by default; pass `--format json` on any verb for a
//! single machine-readable JSON line. Exit codes follow the table every
//! 198x build tool shares ([`exit`], printed by `--help`). On failure a
//! diagnostic goes to stderr. A mastered `.adf` is written atomically (temp
//! file, then rename).

use format198x_commodore_amiga_adf::{
    DD, Disk, Entry, EntryKind, FileSystem, Geometry, HD, Volume,
};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};

mod fixture;

/// Exit codes, one per kind of failure, the same as `build198x`'s so a
/// script can act on the code alone. A test in `build198x` holds the two
/// printed tables equal.
mod exit {
    /// A check ran and said no: `verify` found damage.
    pub const CHECK_FAILED: u8 = 1;
    /// A usage or argument error.
    pub const USAGE: u8 = 2;
    /// An input is missing, unreadable or the wrong format.
    pub const INPUT: u8 = 3;
    /// The inputs are valid, but the output can't be built from them.
    pub const BUILD: u8 = 4;
    /// The output exists (without `--force`) or can't be written.
    pub const OUTPUT: u8 = 5;

    /// What each verb's own help says, so none repeats the table.
    pub const POINTER: &str = "exit codes: the same for every command; see `build198x-adf --help`";

    /// The table `--help` prints. It must match `build198x`'s exactly.
    pub const TABLE: &str = "exit codes (the same for every command):\n\
        \x20 0  success\n\
        \x20 1  check failed: verify found damage, or lint found listings unlike LIST\n\
        \x20 2  usage or argument error\n\
        \x20 3  input missing, unreadable or the wrong format\n\
        \x20 4  valid input, but the output can't be built from it (e.g. it doesn't fit)\n\
        \x20 5  output exists (without --force) or can't be written\n\
        \x20 6  partial batch: some inputs succeeded, some failed";
}

/// The exit code for a disk that can't be built. AmigaDOS refusing a name or
/// path the arguments gave is a usage error; anything else, such as a full
/// disk, means the output can't be built.
fn build_code(e: &format198x_commodore_amiga_adf::Error) -> u8 {
    use format198x_commodore_amiga_adf::Error;
    match e {
        Error::InvalidName { .. } | Error::BadPath { .. } => exit::USAGE,
        _ => exit::BUILD,
    }
}

/// The exit code for a disk that can't be read from. A path that isn't on
/// it leaves the disk sound, so the output can't be built; anything else
/// means the disk itself can't be read.
fn read_code(e: &format198x_commodore_amiga_adf::Error) -> u8 {
    use format198x_commodore_amiga_adf::Error;
    match e {
        Error::NotFound { .. } | Error::BadPath { .. } => exit::BUILD,
        _ => exit::INPUT,
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    run(&args)
}

/// Top-level verb dispatch. A leading `master`/`create`/`verify`/`info` selects
/// the verb; anything else is an implicit `master` (the shorthand
/// `build198x-adf <exe> -o <out.adf>`), preserving the pre-verb interface.
fn run(args: &[String]) -> ExitCode {
    match args.first().map(String::as_str) {
        Some("--help" | "-h") => {
            println!("{}", top_usage());
            ExitCode::SUCCESS
        }
        Some("--version" | "-V") => {
            println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("master") => cmd_master(&args[1..]),
        Some("create") => cmd_create(&args[1..]),
        Some("verify") => cmd_verify(&args[1..]),
        Some("info") => cmd_info(&args[1..]),
        Some("extract") => cmd_extract(&args[1..]),
        Some("manifest" | "inspect") => cmd_manifest(&args[1..]),
        Some("mutate") => fixture::run(&args[1..]),
        _ => cmd_master(args),
    }
}

const ADF_MANIFEST_SCHEMA: &str = "build198x.adf.provenance.v1";
const FORMAT198X_ADF_VERSION: &str = "0.3.5";

fn cmd_manifest(args: &[String]) -> ExitCode {
    let path = match single_disk_arg("manifest", args) {
        Ok(path) => path,
        Err(code) => return code,
    };
    let img = match read_bytes(&path) {
        Ok(img) => img,
        Err(code) => return code,
    };
    match manifest_json(&img) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("build198x-adf: {error}");
            ExitCode::from(exit::INPUT)
        }
    }
}

fn manifest_json(img: &[u8]) -> Result<String, String> {
    let disk = Disk::open(img).map_err(|error| error.to_string())?;
    let volume = disk
        .volume_provenance()
        .map_err(|error| error.to_string())?;
    let geometry = disk.geometry();
    let entries = recursive_entries(&disk)?;
    let report = disk.check();
    let hash = sha256_hex(img);
    let mut out = format!(
        "{{\"schema\":\"{ADF_MANIFEST_SCHEMA}\",\"cli_version\":\"{}\",\"library\":{{\"name\":\"format198x-commodore-amiga-adf\",\"version\":\"{FORMAT198X_ADF_VERSION}\"}},\"disk\":{{\"sha256\":\"{hash}\",\"bytes\":{},\"geometry\":{{\"cylinders\":{},\"heads\":{},\"sectors_per_track\":{},\"blocks\":{}}},\"filesystem\":\"{}\",\"label\":\"{}\"}},\"boot\":{{\"checksum_valid\":{}}},\"root\":{{\"block\":{},\"bitmap_valid_flag\":{},\"bitmap_blocks\":{},\"bitmap_extension\":{}}},\"entries\":[",
        env!("CARGO_PKG_VERSION"),
        img.len(),
        geometry.cylinders,
        geometry.heads,
        geometry.sectors_per_track,
        geometry.blocks(),
        disk.filesystem().name(),
        json_escape(&disk.label()),
        volume.boot_checksum_valid,
        volume.root_block,
        volume.bitmap_valid_flag,
        json_u32_array(&volume.bitmap_blocks),
        volume
            .bitmap_extension
            .map_or_else(|| "null".to_owned(), |block| block.to_string())
    );
    for (index, entry) in entries.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let provenance = disk
            .inspect(&entry.name)
            .map_err(|error| error.to_string())?;
        let component = provenance
            .components
            .last()
            .ok_or_else(|| format!("{}: missing provenance", entry.name))?;
        let kind = if entry.kind == EntryKind::File {
            "file"
        } else {
            "dir"
        };
        out.push_str(&format!(
            "{{\"path\":\"{}\",\"kind\":\"{kind}\",\"size\":{},\"resolution\":{{\"parent_block\":{},\"hash_bucket\":{},\"collision_hops\":{},\"header_block\":{},\"primary_type\":{},\"secondary_type\":{},\"stored_parent\":{},\"parent_valid\":{}}}",
            json_escape(&entry.name), entry.size, component.parent_block, component.hash_bucket,
            json_u32_array(&component.collision_hops), component.header_block, component.primary_type,
            component.secondary_type, component.stored_parent, component.stored_parent == component.parent_block
        ));
        if let Some(file) = provenance.file {
            let capacity = if disk.filesystem() == FileSystem::Ofs {
                488u32
            } else {
                512u32
            };
            out.push_str(&format!(
                ",\"file\":{{\"declared_size\":{},\"extension_blocks\":{},\"pointer_table_data\":{},\"logical_ranges\":[",
                file.declared_size, json_u32_array(&file.extension_blocks), json_u32_array(&file.pointer_table_data)
            ));
            for (data_index, block) in file.pointer_table_data.iter().enumerate() {
                if data_index > 0 {
                    out.push(',');
                }
                let start = u32::try_from(data_index)
                    .unwrap_or(u32::MAX)
                    .saturating_mul(capacity);
                let end = start.saturating_add(capacity).min(file.declared_size);
                out.push_str(&format!(
                    "{{\"block\":{block},\"start\":{start},\"end\":{end}}}"
                ));
            }
            out.push_str("],\"ofs_linked_data\":[");
            for (data_index, data) in file.ofs_data_chain.iter().enumerate() {
                if data_index > 0 {
                    out.push(',');
                }
                out.push_str(&format!(
                    "{{\"block\":{},\"header_key\":{},\"sequence\":{},\"data_size\":{},\"next_data\":{},\"checksum_valid\":{}}}",
                    data.block, data.header_key, data.sequence, data.data_size,
                    data.next_data.map_or_else(|| "null".to_owned(), |block| block.to_string()), data.checksum_valid
                ));
            }
            out.push_str("]}");
        }
        out.push('}');
    }
    out.push_str("],\"verification\":{");
    out.push_str(&format!("\"sound\":{},\"problems\":[", report.is_sound()));
    for (index, problem) in report.problems.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&format!("\"{}\"", json_escape(&problem.to_string())));
    }
    out.push_str("]}}");
    Ok(out)
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            hex.push(char::from_digit(u32::from(byte >> 4), 16).unwrap_or('0'));
            hex.push(char::from_digit(u32::from(byte & 0xf), 16).unwrap_or('0'));
            hex
        })
}

fn json_u32_array(values: &[u32]) -> String {
    let values: Vec<String> = values.iter().map(u32::to_string).collect();
    format!("[{}]", values.join(","))
}

/// The output format shared by every verb: human-readable text (default) or a
/// single JSON line (`--format json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Text,
    Json,
}

/// Pull `--format <text|json>` out of an argument list, returning the chosen
/// format and the remaining arguments. Defaults to text. Errors on a missing or
/// unrecognised value.
fn take_format(args: &[String]) -> Result<(Format, Vec<String>), String> {
    let mut fmt = Format::Text;
    let mut rest = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--format" {
            i += 1;
            match args.get(i).map(String::as_str) {
                Some("text") => fmt = Format::Text,
                Some("json") => fmt = Format::Json,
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

// ---------------------------------------------------------------------------
// master
// ---------------------------------------------------------------------------

fn cmd_master(args: &[String]) -> ExitCode {
    let (fmt, rest) = match take_format(args) {
        Ok(v) => v,
        Err(e) => return arg_error(&e),
    };

    let mut exe_path: Option<&String> = None;
    let mut out_path: Option<&String> = None;
    let mut volume: Option<String> = None;
    let mut name: Option<String> = None;
    let mut protect = 0;
    let mut fs = FileSystem::Ofs;
    let mut force = false;
    let mut geometry = DD;

    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--help" | "-h" => {
                println!("{}\n\n{}", usage(), exit::POINTER);
                return ExitCode::SUCCESS;
            }
            "--ffs" => fs = FileSystem::Ffs,
            "--ofs" => fs = FileSystem::Ofs,
            "--dd" => geometry = DD,
            "--hd" => geometry = HD,
            "--force" => force = true,
            "-o" | "--output" => {
                i += 1;
                match rest.get(i) {
                    Some(v) => out_path = Some(v),
                    None => return arg_error("-o needs a path"),
                }
            }
            "--volume" => {
                i += 1;
                match rest.get(i) {
                    Some(v) => volume = Some(v.clone()),
                    None => return arg_error("--volume needs a label"),
                }
            }
            "--name" => {
                i += 1;
                match rest.get(i) {
                    Some(v) => name = Some(v.clone()),
                    None => return arg_error("--name needs a value"),
                }
            }
            "--protect" => {
                i += 1;
                match rest.get(i) {
                    Some(v) => match parse_protection(v) {
                        Ok(bits) => protect = bits,
                        Err(e) => return arg_error(&e),
                    },
                    None => return arg_error("--protect needs RWED letters"),
                }
            }
            other if other.starts_with('-') => {
                return arg_error(&format!("unknown flag `{other}`"));
            }
            _ => {
                if exe_path.is_some() {
                    return arg_error("more than one executable given");
                }
                exe_path = Some(&rest[i]);
            }
        }
        i += 1;
    }

    let Some(exe_path) = exe_path else {
        return arg_error("no executable given");
    };
    let Some(out_path) = out_path else {
        return arg_error("no output path given (-o <out.adf>)");
    };

    let exe = match read_bytes(exe_path) {
        Ok(b) => b,
        Err(code) => return code,
    };

    // Defaults: on-disk file name is the exe's basename; volume is that name
    // with its first letter capitalised (matching `build198x adf`).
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

    let img = match assemble_master(&exe, &name, &volume, fs, geometry, protect) {
        Ok(img) => img,
        Err(e) => {
            eprintln!("build198x-adf: {e}");
            return ExitCode::from(build_code(&e));
        }
    };

    if aliases_input(Path::new(out_path), &[exe_path]) {
        eprintln!(
            "build198x-adf: {out_path} is the executable being mastered; write to another path"
        );
        return ExitCode::from(exit::OUTPUT);
    }
    // Replacing a disk needs --force, as with image and tape outputs.
    if !force && Path::new(out_path).symlink_metadata().is_ok() {
        eprintln!(
            "build198x-adf: {} exists (pass --force to replace it)",
            Path::new(out_path).display()
        );
        return ExitCode::from(exit::OUTPUT);
    }
    if let Err(e) = write_atomic(Path::new(out_path), &img) {
        eprintln!("build198x-adf: {e}");
        return ExitCode::from(exit::OUTPUT);
    }

    let line = match fmt {
        Format::Text => master_text(out_path, img.len(), &volume, &name, fs, exe.len()),
        Format::Json => master_json(out_path, img.len(), &volume, &name, fs, exe.len()),
    };
    println!("{line}");
    ExitCode::SUCCESS
}

fn assemble_master(
    exe: &[u8],
    name: &str,
    label: &str,
    fs: FileSystem,
    geometry: Geometry,
    protect: u32,
) -> Result<Vec<u8>, format198x_commodore_amiga_adf::Error> {
    let mut volume = Volume::new(label, fs);
    volume.set_geometry(geometry);
    volume.add_file("s/startup-sequence", format!("{name}\n").as_bytes())?;
    volume.add_file_with_protection(name, exe, protect)?;
    volume.set_bootable(true);
    volume.build()
}

fn master_text(
    out_path: &str,
    img_len: usize,
    volume: &str,
    name: &str,
    fs: FileSystem,
    exe_len: usize,
) -> String {
    format!(
        "{out_path}: {}K {} disk \"{volume}\", {name} ({exe_len} bytes)",
        img_len / 1024,
        fs.name().to_uppercase(),
    )
}

fn master_json(
    out_path: &str,
    img_len: usize,
    volume: &str,
    name: &str,
    fs: FileSystem,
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

// ---------------------------------------------------------------------------
// verify
// ---------------------------------------------------------------------------

fn cmd_verify(args: &[String]) -> ExitCode {
    let (fmt, rest) = match take_format(args) {
        Ok(v) => v,
        Err(e) => return verb_arg_error("verify", &e),
    };
    let path = match single_disk_arg("verify", &rest) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let img = match read_bytes(&path) {
        Ok(b) => b,
        Err(code) => return code,
    };
    run_verify(&img, &path, fmt)
}

/// Open and deep-verify an in-memory image, printing the verdict. Split from
/// `cmd_verify` so the open/verify/error paths are testable without a file.
fn run_verify(img: &[u8], path: &str, fmt: Format) -> ExitCode {
    let disk = match Disk::open(img) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("build198x-adf: {e}");
            return ExitCode::from(exit::CHECK_FAILED);
        }
    };
    if let Err(e) = disk.verify() {
        eprintln!("build198x-adf: {e}");
        return ExitCode::from(exit::CHECK_FAILED);
    }
    let line = match fmt {
        Format::Text => verify_text(path, img.len(), disk.filesystem(), &disk.label()),
        Format::Json => verify_json(path, disk.filesystem(), &disk.label()),
    };
    println!("{line}");
    ExitCode::SUCCESS
}

fn verify_text(path: &str, img_len: usize, fs: FileSystem, label: &str) -> String {
    format!(
        "{path}: OK — {}K {} \"{label}\"",
        img_len / 1024,
        fs.name().to_uppercase(),
    )
}

fn verify_json(path: &str, fs: FileSystem, label: &str) -> String {
    format!(
        "{{\"tool\":\"adf\",\"command\":\"verify\",\"input\":\"{}\",\"filesystem\":\"{}\",\"label\":\"{}\",\"result\":\"ok\"}}",
        json_escape(path),
        fs.name(),
        json_escape(label)
    )
}

// ---------------------------------------------------------------------------
// info
// ---------------------------------------------------------------------------

fn cmd_info(args: &[String]) -> ExitCode {
    let (fmt, rest) = match take_format(args) {
        Ok(v) => v,
        Err(e) => return verb_arg_error("info", &e),
    };
    let recursive = rest.iter().any(|arg| arg == "--recursive");
    let rest: Vec<String> = rest
        .into_iter()
        .filter(|arg| arg != "--recursive")
        .collect();
    let path = match single_disk_arg("info", &rest) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let img = match read_bytes(&path) {
        Ok(b) => b,
        Err(code) => return code,
    };
    run_info(&img, &path, fmt, recursive)
}

/// Open an in-memory image and print its label, filesystem, and root listing.
/// Split from `cmd_info` for the same file-free testability as `run_verify`.
fn run_info(img: &[u8], path: &str, fmt: Format, recursive: bool) -> ExitCode {
    let disk = match Disk::open(img) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("build198x-adf: {e}");
            return ExitCode::from(exit::INPUT);
        }
    };
    let entries = match if recursive {
        recursive_entries(&disk)
    } else {
        disk.list("").map(sorted_entries).map_err(|e| e.to_string())
    } {
        Ok(e) => e,
        Err(e) => {
            eprintln!("build198x-adf: {e}");
            return ExitCode::from(exit::INPUT);
        }
    };
    let line = match fmt {
        Format::Text => info_text(
            path,
            img.len(),
            disk.filesystem(),
            &disk.label(),
            &entries,
            recursive,
        ),
        Format::Json => info_json(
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
fn sorted_entries(mut entries: Vec<Entry>) -> Vec<Entry> {
    entries.sort_by(|a, b| amiga_name_cmp(&a.name, &b.name));
    entries
}

fn amiga_name_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.bytes()
        .map(|byte| byte.to_ascii_lowercase())
        .cmp(b.bytes().map(|byte| byte.to_ascii_lowercase()))
        .then_with(|| a.cmp(b))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct InfoEntry {
    path: String,
    kind: EntryKind,
    size: u32,
}

fn recursive_entries(disk: &Disk<'_>) -> Result<Vec<Entry>, String> {
    let mut flat = Vec::new();
    let mut seen_dirs = std::collections::BTreeSet::new();
    seen_dirs.insert(
        disk.volume_provenance()
            .map_err(|e| e.to_string())?
            .root_block,
    );
    walk_directory(disk, "", &mut seen_dirs, &mut flat)?;
    Ok(flat
        .into_iter()
        .map(|entry: InfoEntry| Entry {
            name: entry.path,
            kind: entry.kind,
            size: entry.size,
        })
        .collect())
}

fn walk_directory(
    disk: &Disk<'_>,
    parent: &str,
    seen_dirs: &mut std::collections::BTreeSet<u32>,
    out: &mut Vec<InfoEntry>,
) -> Result<(), String> {
    for entry in sorted_entries(disk.list(parent).map_err(|e| e.to_string())?) {
        let path = if parent.is_empty() {
            entry.name.clone()
        } else {
            format!("{parent}/{}", entry.name)
        };
        out.push(InfoEntry {
            path: path.clone(),
            kind: entry.kind,
            size: entry.size,
        });
        if entry.kind == EntryKind::Directory {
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
            walk_directory(disk, &path, seen_dirs, out)?;
        }
    }
    Ok(())
}

fn info_text(
    path: &str,
    img_len: usize,
    fs: FileSystem,
    label: &str,
    entries: &[Entry],
    _recursive: bool,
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
                EntryKind::File => ("file", e.size.to_string()),
                EntryKind::Directory => ("dir", "-".to_owned()),
            };
            (e.name.as_str(), kind, size)
        })
        .collect();
    let name_w = rows
        .iter()
        .map(|(n, ..)| n.chars().count())
        .chain(std::iter::once(4)) // "NAME"
        .max()
        .unwrap_or(4);
    let size_w = rows
        .iter()
        .map(|(.., s)| s.len())
        .chain(std::iter::once(4)) // "SIZE"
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

fn info_json(
    path: &str,
    img_len: usize,
    fs: FileSystem,
    label: &str,
    entries: &[Entry],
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
            EntryKind::File => "file",
            EntryKind::Directory => "dir",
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

// ---------------------------------------------------------------------------
// extract
// ---------------------------------------------------------------------------

/// `extract <disk.adf> <amiga-path> -o <host-path> [--force]` — copy one file's
/// exact bytes out of an ADF. The source image is only ever read.
fn cmd_extract(args: &[String]) -> ExitCode {
    let (fmt, rest) = match take_format(args) {
        Ok(v) => v,
        Err(e) => return verb_arg_error("extract", &e),
    };

    let mut positional: Vec<&String> = Vec::new();
    let mut out_path: Option<&String> = None;
    let mut force = false;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--help" | "-h" => {
                println!("{}\n\n{}", verb_usage("extract"), exit::POINTER);
                return ExitCode::SUCCESS;
            }
            "--force" => force = true,
            "-o" | "--output" => {
                i += 1;
                match rest.get(i) {
                    Some(v) => out_path = Some(v),
                    None => return verb_arg_error("extract", "-o needs a path"),
                }
            }
            other if other.starts_with('-') => {
                return verb_arg_error("extract", &format!("unknown flag `{other}`"));
            }
            _ => positional.push(&rest[i]),
        }
        i += 1;
    }
    let [disk_path, amiga_path] = positional[..] else {
        return verb_arg_error("extract", "expected <disk.adf> <amiga-path>");
    };
    let Some(out_path) = out_path else {
        return verb_arg_error("extract", "no output path given (-o <host-path>)");
    };

    let img = match read_bytes(disk_path) {
        Ok(b) => b,
        Err(code) => return code,
    };
    let out = Path::new(out_path);
    if let Err(e) = check_extract_destination(Path::new(disk_path), out, force) {
        eprintln!("build198x-adf: {e}");
        return ExitCode::from(exit::OUTPUT);
    }
    let extracted = match extract_file(&img, amiga_path) {
        Ok(x) => x,
        Err((code, e)) => {
            eprintln!("build198x-adf: {disk_path}: {e}");
            return ExitCode::from(code);
        }
    };
    if let Err(e) = write_atomic(out, &extracted.bytes) {
        eprintln!("build198x-adf: {e}");
        return ExitCode::from(exit::OUTPUT);
    }

    let line = match fmt {
        Format::Text => format!(
            "{out_path}: {} from {disk_path}:{} ({})",
            plural(extracted.bytes.len(), "byte"),
            extracted.resolved,
            extracted.fs.name().to_uppercase(),
        ),
        Format::Json => format!(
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
struct Extracted {
    resolved: String,
    fs: FileSystem,
    bytes: Vec<u8>,
}

/// Resolve `amiga_path` on the disk the way AmigaDOS does (case-insensitively)
/// and read the file it names. Directories, the root, and anything the
/// library reports as missing or corrupt are errors.
fn extract_file(img: &[u8], amiga_path: &str) -> Result<Extracted, (u8, String)> {
    let failed = |e: format198x_commodore_amiga_adf::Error| (read_code(&e), e.to_string());
    let disk = Disk::open(img).map_err(failed)?;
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
    Ok(Extracted {
        resolved,
        fs: disk.filesystem(),
        bytes,
    })
}

/// Refuse to replace an existing file unless `--force` was given, and never
/// write over the disk being read, even with it.
fn check_extract_destination(disk: &Path, out: &Path, force: bool) -> Result<(), String> {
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

// ---------------------------------------------------------------------------
// create — the general Volume builder
// ---------------------------------------------------------------------------

fn cmd_create(args: &[String]) -> ExitCode {
    let (fmt, rest) = match take_format(args) {
        Ok(v) => v,
        Err(e) => return verb_arg_error("create", &e),
    };

    let mut out_path: Option<String> = None;
    let mut label: Option<String> = None;
    let mut adds: Vec<(String, String)> = Vec::new();
    let mut protections: Vec<(String, u32)> = Vec::new();
    let mut mkdirs: Vec<String> = Vec::new();
    let mut bootable = false;
    let mut startup: Option<String> = None;
    let mut fs = FileSystem::Ofs;
    let mut force = false;
    let mut geometry = DD;

    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--help" | "-h" => {
                println!("{}\n\n{}", verb_usage("create"), exit::POINTER);
                return ExitCode::SUCCESS;
            }
            "--ffs" => fs = FileSystem::Ffs,
            "--ofs" => fs = FileSystem::Ofs,
            "--dd" => geometry = DD,
            "--hd" => geometry = HD,
            "--force" => force = true,
            "--bootable" => bootable = true,
            "--label" => {
                i += 1;
                match rest.get(i) {
                    Some(v) => label = Some(v.clone()),
                    None => return verb_arg_error("create", "--label needs a value"),
                }
            }
            "--startup" => {
                i += 1;
                match rest.get(i) {
                    Some(v) => startup = Some(v.clone()),
                    None => return verb_arg_error("create", "--startup needs a command"),
                }
            }
            "--mkdir" => {
                i += 1;
                match rest.get(i) {
                    Some(v) => mkdirs.push(v.clone()),
                    None => return verb_arg_error("create", "--mkdir needs a path"),
                }
            }
            "--add" => {
                i += 1;
                match rest.get(i) {
                    Some(v) => match parse_add(v) {
                        Ok(pair) => adds.push(pair),
                        Err(e) => return verb_arg_error("create", &e),
                    },
                    None => return verb_arg_error("create", "--add needs a host file"),
                }
            }
            "--protect-file" => {
                i += 1;
                match rest.get(i) {
                    Some(v) => match parse_file_protection(v) {
                        Ok(rule) => protections.push(rule),
                        Err(e) => return verb_arg_error("create", &e),
                    },
                    None => {
                        return verb_arg_error(
                            "create",
                            "--protect-file needs <dest>=<RWED letters>",
                        );
                    }
                }
            }
            other if other.starts_with('-') => {
                return verb_arg_error("create", &format!("unknown flag `{other}`"));
            }
            _ => {
                if out_path.is_some() {
                    return verb_arg_error("create", "more than one output path given");
                }
                out_path = Some(rest[i].clone());
            }
        }
        i += 1;
    }

    let Some(out_path) = out_path else {
        return verb_arg_error("create", "no output path given (<out.adf>)");
    };
    let label = label.unwrap_or_else(|| default_label(&out_path));
    if let Err(e) = validate_protections(&adds, &protections) {
        return verb_arg_error("create", &e);
    }
    if startup.is_some() {
        bootable = true; // a startup-sequence only runs on a bootable disk
    }

    let img = match build_volume(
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
        eprintln!("build198x-adf: {out_path} is a file being added; write to another path");
        return ExitCode::from(exit::OUTPUT);
    }
    // Replacing a disk needs --force, as with image and tape outputs.
    if !force && Path::new(&out_path).symlink_metadata().is_ok() {
        eprintln!(
            "build198x-adf: {} exists (pass --force to replace it)",
            Path::new(&out_path).display()
        );
        return ExitCode::from(exit::OUTPUT);
    }
    if let Err(e) = write_atomic(Path::new(&out_path), &img) {
        eprintln!("build198x-adf: {e}");
        return ExitCode::from(exit::OUTPUT);
    }

    let files = adds.len() + usize::from(startup.is_some());
    let dirs = mkdirs.len();
    let line = match fmt {
        Format::Text => create_text(&out_path, img.len(), fs, &label, bootable, files, dirs),
        Format::Json => create_json(&out_path, img.len(), fs, &label, bootable, files, dirs),
    };
    println!("{line}");
    ExitCode::SUCCESS
}

/// Parse an `--add` spec `host[=dest]` into `(host, dest)`. Without `=`, the
/// destination is the host basename at the root. A `dest` ending in `/` keeps
/// the host basename inside that directory. Split on the first `=` so Windows
/// drive-letter host paths (`C:\x=c/x`) survive.
fn parse_add(spec: &str) -> Result<(String, String), String> {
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
                    let base = host_basename(host);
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
        None => Ok((spec.to_owned(), host_basename(spec))),
    }
}

/// Parse the permissions a file should have. AmigaDOS stores RWED active-low,
/// so omitted letters become set bits in the on-disk protection word.
fn parse_protection(spec: &str) -> Result<u32, String> {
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

fn parse_file_protection(spec: &str) -> Result<(String, u32), String> {
    let Some((path, letters)) = spec.split_once('=') else {
        return Err(format!(
            "--protect-file {spec}: expected <dest>=<RWED letters>"
        ));
    };
    if path.is_empty() {
        return Err(format!("--protect-file {spec}: empty destination"));
    }
    Ok((path.to_owned(), parse_protection(letters)?))
}

fn validate_protections(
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

/// The final path component of a host path, honouring the host OS separators.
fn host_basename(host: &str) -> String {
    Path::new(host)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| host.to_owned())
}

/// The default volume label: the output filename stem, first letter capitalised
/// (`game.adf` -> `Game`), matching how `master` derives its volume label.
fn default_label(out_path: &str) -> String {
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

/// Read each host file and assemble the volume, mapping any failure to `exit 1`
/// with a stderr diagnostic. Reading is split from [`assemble_volume`] so the
/// build logic stays testable with in-memory bytes.
#[allow(clippy::too_many_arguments)] // One parameter per `create` option.
fn build_volume(
    label: &str,
    fs: FileSystem,
    geometry: Geometry,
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
                eprintln!("build198x-adf: cannot read {host}: {e}");
                return Err(ExitCode::from(exit::INPUT));
            }
        }
    }
    match assemble_volume(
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
            eprintln!("build198x-adf: {e}");
            Err(ExitCode::from(build_code(&e)))
        }
    }
}

/// Build an ADF image from in-memory contents: directories, then files (each a
/// `(dest, bytes)`), then an optional `s/startup-sequence`. Pure over the
/// library `Volume`, so it is unit-testable without touching the disk.
#[allow(clippy::too_many_arguments)] // One parameter per `create` option.
fn assemble_volume(
    label: &str,
    fs: FileSystem,
    geometry: Geometry,
    bootable: bool,
    mkdirs: &[String],
    files: &[(String, Vec<u8>)],
    protections: &[(String, u32)],
    startup: Option<&str>,
) -> Result<Vec<u8>, format198x_commodore_amiga_adf::Error> {
    let mut vol = Volume::new(label, fs);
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

fn create_text(
    out_path: &str,
    img_len: usize,
    fs: FileSystem,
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
        plural(files, "file"),
        plural(dirs, "dir"),
    )
}

fn create_json(
    out_path: &str,
    img_len: usize,
    fs: FileSystem,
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
fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        format!("1 {word}")
    } else {
        format!("{n} {word}s")
    }
}

// ---------------------------------------------------------------------------
// shared helpers
// ---------------------------------------------------------------------------

/// Read a file, reporting a read failure as `exit 1` with a stderr diagnostic.
fn read_bytes(path: &str) -> Result<Vec<u8>, ExitCode> {
    match std::fs::read(path) {
        Ok(b) => Ok(b),
        Err(e) => {
            eprintln!("build198x-adf: cannot read {path}: {e}");
            Err(ExitCode::from(exit::INPUT))
        }
    }
}

/// Parse a read verb's single `<disk.adf>` positional (plus `-h`/`--help`).
/// `Err` carries the exit code: `SUCCESS` for help, `2` for a usage error.
fn single_disk_arg(verb: &str, rest: &[String]) -> Result<String, ExitCode> {
    let mut path: Option<&String> = None;
    for a in rest {
        match a.as_str() {
            "--help" | "-h" => {
                println!("{}\n\n{}", verb_usage(verb), exit::POINTER);
                return Err(ExitCode::SUCCESS);
            }
            other if other.starts_with('-') => {
                return Err(verb_arg_error(verb, &format!("unknown flag `{other}`")));
            }
            _ => {
                if path.is_some() {
                    return Err(verb_arg_error(verb, "more than one .adf given"));
                }
                path = Some(a);
            }
        }
    }
    match path {
        Some(p) => Ok(p.clone()),
        None => Err(verb_arg_error(verb, "no .adf given")),
    }
}

fn arg_error(msg: &str) -> ExitCode {
    eprintln!("build198x-adf: {msg}\n\n{}", usage());
    ExitCode::from(exit::USAGE)
}

fn verb_arg_error(verb: &str, msg: &str) -> ExitCode {
    eprintln!("build198x-adf {verb}: {msg}\n\n{}", verb_usage(verb));
    ExitCode::from(exit::USAGE)
}

fn top_usage() -> String {
    "build198x-adf — master, create, verify, and inspect bootable Amiga ADF floppies\n\n\
     Usage:\n\
     \x20 build198x-adf <exe> -o <out.adf> [flags]         master (shorthand)\n\
     \x20 build198x-adf master <exe> -o <out.adf> [flags]  master a hunk exe into a bootable disk\n\
     \x20 build198x-adf create <out.adf> [flags]           build a volume from files and dirs\n\
     \x20 build198x-adf verify <disk.adf>                  check an ADF's integrity\n\
     \x20 build198x-adf info <disk.adf> [--recursive]       show label, filesystem, and contents\n\
     \x20 build198x-adf extract <disk.adf> <path> -o <out>  copy one file's bytes out of a disk\n\
     \x20 build198x-adf manifest <disk.adf>                 emit canonical provenance JSON\n\
     \x20 build198x-adf mutate <disk.adf> <mutation> -o <out.adf>  write a negative-test fixture\n\n\
     Every verb takes --format text|json (default text). Run `<verb> --help`\n\
     for the verb's own options, or `--version` for the tool's version.\n\n"
        .to_owned()
        + exit::TABLE
}

fn verb_usage(verb: &str) -> String {
    match verb {
        "mutate" => format!(
            "build198x-adf mutate <disk.adf> <mutation> [--path <amiga-path>] -o <out.adf> [--force] [--format text|json]\n\n\
             Mutations: {}\n\n\
             A *-checksum mutation breaks only that checksum. The others change one\n\
             structural field and repair the checksum, so only the structural check\n\
             fails. Every mutation except boot-, root- and bitmap-checksum needs\n\
             --path. The source must pass verification. An existing output is replaced\n\
             only with --force, and never when it is the source.",
            fixture::names()
        ),
        "create" => "build198x-adf create — build an ADF volume from files and directories\n\n\
             Usage:\n\
             \x20 build198x-adf create <out.adf> [options]\n\n\
             Options:\n\
             \x20     --label <name>     volume label (default: capitalised output stem)\n\
             \x20     --add <host>[=<dest>]  add a host file at <dest> (repeatable;\n\
             \x20                       dest defaults to the basename; a trailing / keeps it)\n\
             \x20     --protect-file <dest>=<rwed>  set one added file's permissions\n\
             \x20     --mkdir <dest>    create an empty directory (repeatable)\n\
             \x20     --bootable        write a boot block (default: not bootable)\n\
             \x20     --startup <cmd>   write s/startup-sequence running <cmd> (implies --bootable)\n\
             \x20     --ofs | --ffs     filesystem (default: --ofs; --ffs needs KS2.0+)\n\
             \x20     --dd | --hd       density (default: --dd, 880K; --hd is 1760K, needs an HD drive)\n\
             \x20     --force           replace an existing disk (refused without it)\n\
             \x20     --format <fmt>    output format: text (default) or json"
            .to_owned(),
        "verify" => "build198x-adf verify — check an ADF's integrity (checksums + structure)\n\n\
             Usage:\n\
             \x20 build198x-adf verify <disk.adf> [--format text|json]\n\n\
             Exits 0 if the disk is sound, 1 if it is corrupt or not an ADF."
            .to_owned(),
        "info" => "build198x-adf info — show an ADF's label, filesystem, and contents\n\n\
             Usage:\n\
             \x20 build198x-adf info <disk.adf> [--recursive] [--format text|json]"
            .to_owned(),
        "extract" => "build198x-adf extract — copy one file's exact bytes out of an ADF\n\n\
             Usage:\n\
             \x20 build198x-adf extract <disk.adf> <amiga-path> -o <host-path> [--force]\n\n\
             <amiga-path> is slash-separated and matched as AmigaDOS matches names,\n\
             ignoring case. The disk is only read. An existing <host-path> is kept\n\
             unless --force is given, and is replaced atomically when it is.\n\n\
             Options:\n\
             \x20 -o, --output <path>   the host file to write (required)\n\
             \x20     --force          replace an existing host file\n\
             \x20     --format <fmt>   output format: text (default) or json"
            .to_owned(),
        "manifest" => "build198x-adf manifest — emit canonical ADF provenance JSON\n\n\
             USAGE:\n\
             \x20 build198x-adf manifest <disk.adf>\n\n\
             The output is schema-versioned, deterministic, and contains no host path or timestamp.\n\
             `inspect` is an alias."
            .to_owned(),
        _ => usage(),
    }
}

fn usage() -> String {
    "build198x-adf master — master a hunk executable into a bootable Amiga floppy\n\n\
     Usage:\n\
     \x20 build198x-adf [master] <exe> -o <out.adf> [--volume <label>] [--name <file>] [--ffs] [--hd] [--force]\n\n\
     Writes an `.adf` that boots straight into the program. OFS is the default\n\
     and boots on a bare A500/KS1.3; --ffs is denser but needs KS2.0+. The disk\n\
     is an 880K DD floppy unless --hd asks for a 1760K one, which needs an HD drive.\n\n\
     Options:\n\
     \x20 -o, --output <path>   the .adf to write (required)\n\
     \x20     --volume <label>  disk volume label (default: capitalised name)\n\
     \x20     --name <file>     on-disk file + startup-sequence command\n\
     \x20                       (default: the executable's basename)\n\
     \x20     --protect <rwed>  executable permissions (default: rwed)\n\
     \x20     --ofs | --ffs     filesystem (default: --ofs; --ffs needs KS2.0+)\n\
     \x20     --dd | --hd       density (default: --dd, 880K; --hd is 1760K, needs an HD drive)\n\
     \x20     --force           replace an existing disk (refused without it)\n\
     \x20     --format <fmt>    output format: text (default) or json\n\
     \x20 -h, --help            show this help"
        .to_owned()
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Whether writing `output` would replace one of `inputs`. Canonical paths
/// catch other spellings of the same file and a symlink to it.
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

/// Write `bytes` to `path` atomically: a temp file in the same directory, then
/// a rename. A failed write leaves nothing behind.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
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
    if let Err(e) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("cannot write {}: {e}", path.display()));
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("cannot write {}: {e}", path.display()));
    }
    Ok(())
}

/// Minimal JSON string escaping for the one-line result objects.
fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A well-formed OFS disk: a file plus two dirs at the root.
    fn good_adf() -> Vec<u8> {
        let mut v = Volume::new("MyGame", FileSystem::Ofs);
        v.add_file("mygame", &[0u8; 2048]).unwrap();
        v.add_dir("c").unwrap();
        v.add_dir("s").unwrap();
        v.build().unwrap()
    }

    #[test]
    fn parse_add_maps_host_to_dest() {
        assert_eq!(
            parse_add("mygame").unwrap(),
            ("mygame".to_owned(), "mygame".to_owned())
        );
        assert_eq!(
            parse_add("art/logo.iff").unwrap(),
            ("art/logo.iff".to_owned(), "logo.iff".to_owned())
        );
        assert_eq!(
            parse_add("boot.exe=c/boot").unwrap(),
            ("boot.exe".to_owned(), "c/boot".to_owned())
        );
        assert_eq!(
            parse_add("logo.iff=art/").unwrap(),
            ("logo.iff".to_owned(), "art/logo.iff".to_owned())
        );
        assert!(parse_add("=dest").is_err());
        assert!(parse_add("host=").is_err());
    }

    #[test]
    fn default_label_capitalises_the_stem() {
        assert_eq!(default_label("game.adf"), "Game");
        assert_eq!(default_label("path/to/cool.adf"), "Cool");
    }

    #[test]
    fn assemble_builds_a_verifiable_disk() {
        let img = assemble_volume(
            "MyGame",
            FileSystem::Ofs,
            DD,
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
        let disk = Disk::open(&img).unwrap();
        disk.verify().unwrap();
        let names: Vec<String> = disk.list("").unwrap().into_iter().map(|e| e.name).collect();
        assert!(names.contains(&"mygame".to_owned()));
        assert!(names.contains(&"readme".to_owned()));
        assert!(names.contains(&"data".to_owned()));
        assert!(names.contains(&"s".to_owned())); // from --startup
        assert_eq!(disk.read("s/startup-sequence").unwrap(), b"mygame\n");
    }

    #[test]
    fn assemble_empty_disk_is_valid() {
        let img =
            assemble_volume("Blank", FileSystem::Ofs, DD, false, &[], &[], &[], None).unwrap();
        let disk = Disk::open(&img).unwrap();
        disk.verify().unwrap();
        assert_eq!(disk.label(), "Blank");
        assert!(disk.list("").unwrap().is_empty());
    }

    #[test]
    fn assemble_is_deterministic() {
        let build = || {
            assemble_volume(
                "D",
                FileSystem::Ffs,
                DD,
                false,
                &["c".to_owned()],
                &[("x".to_owned(), vec![1, 2, 3])],
                &[],
                None,
            )
            .unwrap()
        };
        assert_eq!(build(), build());
    }

    #[test]
    fn protection_letters_are_encoded_active_low() {
        assert_eq!(parse_protection("rwed").unwrap(), 0x00);
        assert_eq!(parse_protection("e").unwrap(), 0x0d);
        assert_eq!(parse_protection("").unwrap(), 0x0f);
        assert!(parse_protection("x").is_err());
        assert!(parse_protection("rr").is_err());
    }

    #[test]
    fn file_protection_must_name_one_added_destination_once() {
        let adds = vec![("host".to_owned(), "c/program".to_owned())];
        assert!(validate_protections(&adds, &[("c/program".to_owned(), 0)]).is_ok());
        assert!(validate_protections(&adds, &[("program".to_owned(), 0)]).is_err());
        assert!(
            validate_protections(
                &adds,
                &[("c/program".to_owned(), 0), ("c/program".to_owned(), 1)]
            )
            .is_err()
        );
    }

    #[test]
    fn default_master_remains_byte_identical_to_the_library_helper() {
        let expected =
            format198x_commodore_amiga_adf::master_fs(b"hunk", "program", "Disk", FileSystem::Ofs)
                .unwrap();
        assert_eq!(
            assemble_master(b"hunk", "program", "Disk", FileSystem::Ofs, DD, 0).unwrap(),
            expected
        );
    }

    #[test]
    fn assemble_writes_requested_file_protection() {
        let img = assemble_volume(
            "Protected",
            FileSystem::Ofs,
            DD,
            false,
            &[],
            &[("program".to_owned(), b"code".to_vec())],
            &[("program".to_owned(), parse_protection("e").unwrap())],
            None,
        )
        .unwrap();
        let evidence = Disk::open(&img).unwrap().inspect("program").unwrap();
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
    fn create_needs_an_output_path() {
        assert_eq!(run(&["create".to_owned()]), ExitCode::from(exit::USAGE));
    }

    #[test]
    fn create_output_shapes() {
        assert_eq!(
            create_json("game.adf", 901120, FileSystem::Ofs, "Game", true, 3, 2),
            "{\"tool\":\"adf\",\"command\":\"create\",\"output\":\"game.adf\",\"filesystem\":\"ofs\",\"label\":\"Game\",\"bootable\":true,\"files\":3,\"dirs\":2,\"bytes\":901120}"
        );
        assert_eq!(
            create_text("game.adf", 901120, FileSystem::Ofs, "Game", true, 3, 2),
            "game.adf: created — 880K OFS \"Game\", 3 files, 2 dirs, bootable"
        );
        assert_eq!(
            create_text("d.adf", 901120, FileSystem::Ffs, "D", false, 1, 0),
            "d.adf: created — 880K FFS \"D\", 1 file, 0 dirs"
        );
    }

    #[test]
    fn json_escape_matches_the_pipeline_tool() {
        assert_eq!(json_escape("plain 123"), "plain 123");
        assert_eq!(json_escape(r#"a"b\c"#), r#"a\"b\\c"#);
        assert_eq!(json_escape("a\nb\tc\u{1}d"), "a\\nb\\tc\\u0001d");
    }

    #[test]
    fn missing_args_are_rejected() {
        assert_eq!(run(&[]), ExitCode::from(exit::USAGE));
        assert_eq!(run(&["x".to_owned()]), ExitCode::from(exit::USAGE));
    }

    #[test]
    fn read_verbs_need_a_disk() {
        assert_eq!(run(&["verify".to_owned()]), ExitCode::from(exit::USAGE));
        assert_eq!(run(&["info".to_owned()]), ExitCode::from(exit::USAGE));
    }

    #[test]
    fn explicit_master_with_no_exe_is_rejected() {
        assert_eq!(run(&["master".to_owned()]), ExitCode::from(exit::USAGE));
    }

    #[test]
    fn bad_format_value_is_a_usage_error() {
        assert_eq!(
            run(&[
                "verify".to_owned(),
                "d.adf".to_owned(),
                "--format".to_owned(),
                "yaml".to_owned()
            ]),
            ExitCode::from(exit::USAGE)
        );
    }

    #[test]
    fn verify_accepts_a_good_disk() {
        assert_eq!(
            run_verify(&good_adf(), "good.adf", Format::Text),
            ExitCode::SUCCESS
        );
        assert_eq!(
            run_verify(&good_adf(), "good.adf", Format::Json),
            ExitCode::SUCCESS
        );
    }

    #[test]
    fn verify_rejects_a_corrupt_disk() {
        let mut img = good_adf();
        img[500] ^= 0xff; // flip a boot-block byte -> boot checksum fails
        assert_eq!(
            run_verify(&img, "bad.adf", Format::Text),
            ExitCode::from(exit::CHECK_FAILED)
        );
    }

    #[test]
    fn verify_rejects_a_non_adf() {
        assert_eq!(
            run_verify(&[0u8; 16], "nope.bin", Format::Text),
            ExitCode::from(exit::CHECK_FAILED)
        );
    }

    #[test]
    fn info_reads_a_good_disk() {
        assert_eq!(
            run_info(&good_adf(), "good.adf", Format::Text, false),
            ExitCode::SUCCESS
        );
        assert_eq!(
            run_info(&good_adf(), "good.adf", Format::Json, false),
            ExitCode::SUCCESS
        );
    }

    #[test]
    fn recursive_info_walks_nested_and_empty_directories() {
        let mut volume = Volume::new("Tree", FileSystem::Ofs);
        volume.add_dir("Empty").expect("valid directory");
        volume
            .add_file("Docs/Nested/large.bin", &vec![0x5a; 40_000])
            .expect("valid file");
        volume.add_file("alpha", b"a").expect("valid file");
        volume.add_file("Beta", b"b").expect("valid file");
        let image = volume.build().expect("volume fits");
        let disk = Disk::open(&image).expect("valid image");
        let entries = recursive_entries(&disk).expect("tree walks");
        let paths: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(
            paths,
            [
                "alpha",
                "Beta",
                "Docs",
                "Docs/Nested",
                "Docs/Nested/large.bin",
                "Empty"
            ]
        );
        assert_eq!(entries[4].size, 40_000);
        let json = info_json(
            "tree.adf",
            image.len(),
            FileSystem::Ofs,
            "Tree",
            &entries,
            true,
        );
        assert!(json.contains("\"path\":\"Docs/Nested/large.bin\""));
    }

    #[test]
    fn manifest_reports_the_resolved_library_version() {
        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let workspace_lock = manifest_dir.join("../../Cargo.lock");
        let lock_path = if workspace_lock.is_file() {
            workspace_lock
        } else {
            // A published package has its own lockfile, outside the workspace.
            manifest_dir.join("Cargo.lock")
        };
        let lock = std::fs::read_to_string(lock_path).expect("resolved Cargo.lock");
        let versions: Vec<&str> = lock
            .split("[[package]]")
            .filter(|package| {
                package
                    .lines()
                    .any(|line| line == "name = \"format198x-commodore-amiga-adf\"")
            })
            .map(|package| {
                package
                    .lines()
                    .find_map(|line| line.strip_prefix("version = \""))
                    .and_then(|version| version.strip_suffix('"'))
                    .expect("resolved library version")
            })
            .collect();
        assert_eq!(versions.len(), 1, "exactly one resolved ADF library");
        let manifest = manifest_json(&good_adf()).expect("manifest");
        let library = format!(
            "\"library\":{{\"name\":\"format198x-commodore-amiga-adf\",\"version\":\"{}\"}}",
            versions[0]
        );
        assert!(
            manifest.contains(&library),
            "manifest must report {library}"
        );
    }

    #[test]
    fn manifest_is_deterministic_complete_and_host_path_free() {
        let mut volume = Volume::new("Evidence", FileSystem::Ofs);
        volume
            .add_file("Docs/large.bin", &vec![0x5a; 40_000])
            .expect("valid file");
        let image = volume.build().expect("volume fits");
        let first = manifest_json(&image).expect("manifest");
        let second = manifest_json(&image).expect("manifest");
        assert_eq!(first, second);
        assert!(first.starts_with("{\"schema\":\"build198x.adf.provenance.v1\""));
        assert!(first.contains("\"sha256\":"));
        assert!(first.contains("\"path\":\"Docs/large.bin\""));
        assert!(first.contains("\"extension_blocks\":["));
        assert!(first.contains("\"pointer_table_data\":["));
        assert!(first.contains("\"ofs_linked_data\":["));
        assert!(first.contains("\"sound\":true"));
        assert!(!first.contains("tree.adf"));
    }

    #[test]
    fn entries_sort_by_name() {
        let e = |name: &str| Entry {
            name: name.to_owned(),
            kind: EntryKind::File,
            size: 0,
        };
        let sorted = sorted_entries(vec![e("s"), e("c"), e("mygame")]);
        let names: Vec<&str> = sorted.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["c", "mygame", "s"]);
    }

    #[test]
    fn entries_use_case_insensitive_order_with_stable_tie_break() {
        let e = |name: &str| Entry {
            name: name.to_owned(),
            kind: EntryKind::File,
            size: 0,
        };
        let sorted = sorted_entries(vec![e("beta"), e("Alpha"), e("alpha"), e("Beta")]);
        let names: Vec<&str> = sorted.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["Alpha", "alpha", "Beta", "beta"]);
    }

    #[test]
    fn info_json_shape() {
        let entries = vec![
            Entry {
                name: "c".to_owned(),
                kind: EntryKind::Directory,
                size: 0,
            },
            Entry {
                name: "mygame".to_owned(),
                kind: EntryKind::File,
                size: 51234,
            },
        ];
        let json = info_json("d.adf", 901120, FileSystem::Ofs, "MyGame", &entries, false);
        assert_eq!(
            json,
            "{\"tool\":\"adf\",\"command\":\"info\",\"input\":\"d.adf\",\"filesystem\":\"ofs\",\"label\":\"MyGame\",\"bytes\":901120,\"entries\":[{\"name\":\"c\",\"kind\":\"dir\",\"size\":0},{\"name\":\"mygame\",\"kind\":\"file\",\"size\":51234}]}"
        );
    }

    #[test]
    fn info_text_lists_and_labels() {
        let entries = vec![
            Entry {
                name: "c".to_owned(),
                kind: EntryKind::Directory,
                size: 0,
            },
            Entry {
                name: "mygame".to_owned(),
                kind: EntryKind::File,
                size: 51234,
            },
        ];
        let text = info_text("d.adf", 901120, FileSystem::Ofs, "MyGame", &entries, false);
        assert!(text.starts_with("d.adf: 880K OFS \"MyGame\""));
        assert!(text.contains("mygame"));
        assert!(text.contains("51234"));
        assert!(text.contains("dir"));
    }

    #[test]
    fn verify_json_shape() {
        assert_eq!(
            verify_json("d.adf", FileSystem::Ffs, "MyGame"),
            "{\"tool\":\"adf\",\"command\":\"verify\",\"input\":\"d.adf\",\"filesystem\":\"ffs\",\"label\":\"MyGame\",\"result\":\"ok\"}"
        );
    }

    #[test]
    fn master_text_is_human_readable() {
        let line = master_text(
            "flock.adf",
            901120,
            "Flock",
            "flock",
            FileSystem::Ofs,
            51234,
        );
        assert_eq!(
            line,
            "flock.adf: 880K OFS disk \"Flock\", flock (51234 bytes)"
        );
    }

    #[test]
    fn master_json_is_unchanged() {
        let line = master_json(
            "flock.adf",
            901120,
            "Flock",
            "flock",
            FileSystem::Ofs,
            51234,
        );
        assert_eq!(
            line,
            "{\"tool\":\"adf\",\"output\":\"flock.adf\",\"volume\":\"Flock\",\"file\":\"flock\",\"filesystem\":\"ofs\",\"bytes\":901120,\"exe_bytes\":51234}"
        );
    }
}
