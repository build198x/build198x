//! Deterministic checksum fixtures for the standalone ADF verifier.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use format198x_commodore_amiga_adf::{Disk, Error};

use super::{Format, json_escape, read_bytes, sha256_hex, take_format, verb_arg_error, verb_usage};

const BLOCK_BYTES: usize = 512;

pub(super) fn run(args: &[String]) -> ExitCode {
    let (format, rest) = match take_format(args) {
        Ok(parsed) => parsed,
        Err(error) => return verb_arg_error("mutate", &error),
    };
    if matches!(rest.as_slice(), [help] if help == "--help" || help == "-h") {
        println!("{}", verb_usage("mutate"));
        return ExitCode::SUCCESS;
    }
    let [input, name, flag, output] = rest.as_slice() else {
        return verb_arg_error(
            "mutate",
            "expected a source, mutation name and -o <out.adf>",
        );
    };
    if !matches!(flag.as_str(), "-o" | "--output") {
        return verb_arg_error("mutate", "expected -o or --output before the destination");
    }
    let fault = match name.as_str() {
        "boot-checksum" => "boot checksum",
        "root-checksum" => "root checksum",
        _ => return verb_arg_error("mutate", &format!("unknown mutation `{name}`")),
    };

    let mut image = match read_bytes(input) {
        Ok(bytes) => bytes,
        Err(code) => return code,
    };
    let source_hash = sha256_hex(&image);
    let (block, offset, old, new) = match change_checksum(&mut image, fault) {
        Ok(change) => change,
        Err(error) => {
            eprintln!("build198x-adf mutate: {input}: {error}");
            return ExitCode::from(1);
        }
    };
    if let Err(error) = write_new(Path::new(output), &image) {
        eprintln!("build198x-adf mutate: {error}");
        return ExitCode::from(1);
    }
    let destination_hash = sha256_hex(&image);
    match format {
        Format::Text => println!(
            "{name}: {input} -> {output}\nblock {block}, image byte offset {offset}, \
             0x{old:08x} -> 0x{new:08x}, checksum repaired: no\n\
             source SHA-256: {source_hash}\ndestination SHA-256: {destination_hash}"
        ),
        Format::Json => println!(
            "{{\"tool\":\"adf\",\"command\":\"mutate\",\"mutation\":\"{name}\",\
             \"input\":\"{}\",\"output\":\"{}\",\"path\":null,\"block\":{block},\
             \"byte_offset\":{offset},\"old_value\":{old},\"new_value\":{new},\
             \"checksum_repaired\":false,\"source_sha256\":\"{source_hash}\",\
             \"destination_sha256\":\"{destination_hash}\"}}",
            json_escape(input),
            json_escape(output),
        ),
    }
    ExitCode::SUCCESS
}

fn change_checksum(image: &mut [u8], fault: &str) -> Result<(u32, usize, u32, u32), String> {
    let disk = Disk::open(image).map_err(|error| error.to_string())?;
    disk.verify()
        .map_err(|error| format!("source failed verification: {error}"))?;

    // AmigaDOS stores the boot checksum in longword 1 and the root block's
    // metadata checksum in longword 5. Use the mounted geometry for DD or HD.
    let (block, field) = if fault == "boot checksum" {
        (0, 4)
    } else {
        (disk.geometry().root_block(), 20)
    };
    let offset = block as usize * BLOCK_BYTES + field;
    let bytes: &mut [u8; 4] = (&mut image[offset..offset + 4])
        .try_into()
        .map_err(|_| "checksum field has the wrong length".to_owned())?;
    let old = u32::from_be_bytes(*bytes);
    let new = old ^ 1;
    *bytes = new.to_be_bytes();

    let fixture = Disk::open(image).map_err(|error| error.to_string())?;
    match fixture.verify() {
        Err(Error::Corrupt { what }) if what == fault => Ok((block, offset, old, new)),
        Err(error) => Err(format!("fixture failed at an unexpected layer: {error}")),
        Ok(()) => Err(format!("source is unsuitable for a {fault} fixture")),
    }
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    // Atomic creation refuses any existing path, including an alias of the
    // source image. An interrupted write can be removed and retried.
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("cannot create {}: {error}", path.display()))?;
    if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        return match std::fs::remove_file(path) {
            Ok(()) => Err(format!("cannot write {}: {error}", path.display())),
            Err(cleanup) => Err(format!(
                "cannot write {}: {error}; cannot remove incomplete fixture: {cleanup}",
                path.display()
            )),
        };
    }
    Ok(())
}
