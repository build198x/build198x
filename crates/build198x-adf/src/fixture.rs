//! Deterministic corruption fixtures for the standalone ADF verifier.
//!
//! Each mutation damages one named structure. A `*-checksum` mutation flips the
//! low bit of a stored checksum and nothing else. Every other mutation changes
//! one structural field and recomputes the checksum of each block it touched,
//! so only the structural check trips. Before anything is written, the result
//! must fail `verify` with the expected reason and `check` with exactly the
//! expected problems; anything else means the fault landed at the wrong layer.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use format198x_commodore_amiga_adf::{Disk, Error, FileSystem, Problem};

use super::{Format, json_escape, read_bytes, sha256_hex, take_format, verb_arg_error, verb_usage};

const BLOCK_BYTES: usize = 512;
/// Allocation bits held by one bitmap block: 127 longwords after the checksum.
const BITMAP_BITS: u32 = 127 * 32;
/// The two boot blocks precede the first block the bitmap tracks.
const RESERVED_BLOCKS: u32 = 2;

struct Mutation {
    name: &'static str,
    needs_path: bool,
    checksum_repaired: bool,
    /// The reason `Disk::verify` must give.
    verify: &'static str,
    /// Exactly the problems `Disk::check` must report, as [`problem_kind`] names them.
    problems: &'static [&'static str],
    apply: fn(&mut [u8], Option<&str>) -> Result<Change, String>,
}

const MUTATIONS: &[Mutation] = &[
    Mutation {
        name: "boot-checksum",
        needs_path: false,
        checksum_repaired: false,
        verify: "boot checksum",
        problems: &["boot checksum"],
        apply: boot_checksum,
    },
    Mutation {
        name: "root-checksum",
        needs_path: false,
        checksum_repaired: false,
        verify: "root checksum",
        problems: &["checksum (root)"],
        apply: root_checksum,
    },
    Mutation {
        name: "bitmap-checksum",
        needs_path: false,
        checksum_repaired: false,
        verify: "bitmap checksum",
        problems: &["checksum (bitmap)"],
        apply: bitmap_checksum,
    },
    Mutation {
        name: "bitmap-free",
        needs_path: true,
        checksum_repaired: true,
        verify: "filesystem structure",
        problems: &["allocated but free"],
        apply: bitmap_free,
    },
    Mutation {
        name: "header-checksum",
        needs_path: true,
        checksum_repaired: false,
        verify: "header checksum",
        problems: &["checksum (header)"],
        apply: header_checksum,
    },
    Mutation {
        name: "hash-chain-loop",
        needs_path: true,
        checksum_repaired: true,
        verify: "directory cycle",
        // check() keeps one visited set for the whole walk, so a link back to
        // a header it has seen is a directory cycle, never a hash-chain one.
        problems: &["cycle (directory)"],
        apply: hash_chain_loop,
    },
    Mutation {
        name: "hash-chain-range",
        needs_path: true,
        checksum_repaired: true,
        verify: "block pointer out of range",
        problems: &["block out of range (hash chain)"],
        apply: hash_chain_range,
    },
    Mutation {
        name: "data-checksum",
        needs_path: true,
        checksum_repaired: false,
        verify: "OFS data-block checksum",
        // check() reads each OFS data checksum twice, once from the pointer
        // table and once along the linked chain, so one bad block reports twice.
        problems: &["checksum (data)", "checksum (data)"],
        apply: data_checksum,
    },
    Mutation {
        name: "data-owner",
        needs_path: true,
        checksum_repaired: true,
        verify: "filesystem structure",
        problems: &["invalid field (header key)"],
        apply: data_owner,
    },
    Mutation {
        name: "data-sequence",
        needs_path: true,
        checksum_repaired: true,
        verify: "filesystem structure",
        problems: &["invalid field (sequence)"],
        apply: data_sequence,
    },
    Mutation {
        name: "data-next",
        needs_path: true,
        checksum_repaired: true,
        verify: "filesystem structure",
        problems: &["data chain mismatch", "short file"],
        apply: data_next,
    },
    Mutation {
        name: "extension-checksum",
        needs_path: true,
        checksum_repaired: false,
        verify: "extension-block checksum",
        problems: &["checksum (extension)"],
        apply: extension_checksum,
    },
    Mutation {
        name: "extension-loop",
        needs_path: true,
        checksum_repaired: true,
        verify: "extension chain loop",
        problems: &["cycle (extension)"],
        apply: extension_loop,
    },
    Mutation {
        name: "extension-range",
        needs_path: true,
        checksum_repaired: true,
        verify: "block pointer out of range",
        problems: &["block out of range (extension)"],
        apply: extension_range,
    },
];

/// The mutation names, in table order, for usage text.
pub(super) fn names() -> String {
    MUTATIONS
        .iter()
        .map(|m| m.name)
        .collect::<Vec<_>>()
        .join("|")
}

/// One changed field: where it is and what it held before and after.
struct Change {
    block: u32,
    offset: usize,
    old: u32,
    new: u32,
}

struct Args {
    input: String,
    name: String,
    output: String,
    path: Option<String>,
    force: bool,
}

fn parse(rest: &[String]) -> Result<Args, String> {
    let mut positional = Vec::new();
    let mut output = None;
    let mut path = None;
    let mut force = false;
    let mut items = rest.iter();
    while let Some(item) = items.next() {
        match item.as_str() {
            "-o" | "--output" => {
                let value = items.next().ok_or("expected a destination after -o")?;
                if output.replace(value.clone()).is_some() {
                    return Err("give -o once".to_owned());
                }
            }
            "--path" => {
                let value = items.next().ok_or("expected an Amiga path after --path")?;
                if path.replace(value.clone()).is_some() {
                    return Err("give --path once".to_owned());
                }
            }
            "--force" => force = true,
            flag if flag.starts_with('-') && flag.len() > 1 => {
                return Err(format!("unknown flag `{flag}`"));
            }
            _ => positional.push(item.clone()),
        }
    }
    let [input, name] = <[String; 2]>::try_from(positional)
        .map_err(|_| "expected a source, mutation name and -o <out.adf>".to_owned())?;
    let output = output.ok_or("expected -o or --output before the destination")?;
    Ok(Args {
        input,
        name,
        output,
        path,
        force,
    })
}

pub(super) fn run(args: &[String]) -> ExitCode {
    let (format, rest) = match take_format(args) {
        Ok(parsed) => parsed,
        Err(error) => return verb_arg_error("mutate", &error),
    };
    if matches!(rest.as_slice(), [help] if help == "--help" || help == "-h") {
        println!("{}\n\n{}", verb_usage("mutate"), super::exit::POINTER);
        return ExitCode::SUCCESS;
    }
    let args = match parse(&rest) {
        Ok(args) => args,
        Err(error) => return verb_arg_error("mutate", &error),
    };
    let Some(mutation) = MUTATIONS.iter().find(|m| m.name == args.name) else {
        return verb_arg_error("mutate", &format!("unknown mutation `{}`", args.name));
    };
    match (mutation.needs_path, &args.path) {
        (true, None) => {
            return verb_arg_error("mutate", &format!("`{}` needs --path", mutation.name));
        }
        (false, Some(_)) => {
            return verb_arg_error(
                "mutate",
                &format!(
                    "`{}` damages the whole volume and takes no --path",
                    mutation.name
                ),
            );
        }
        _ => {}
    }

    let mut image = match read_bytes(&args.input) {
        Ok(bytes) => bytes,
        Err(code) => return code,
    };
    let source_hash = sha256_hex(&image);
    let change = match mutate(&mut image, mutation, args.path.as_deref()) {
        Ok(change) => change,
        Err((code, error)) => {
            eprintln!("build198x-adf mutate: {}: {error}", args.input);
            return ExitCode::from(code);
        }
    };
    let output = Path::new(&args.output);
    // Never write over the source, even with --force.
    if super::aliases_input(output, &[&args.input]) {
        eprintln!(
            "build198x-adf mutate: {} is the disk being mutated; write to another path",
            output.display()
        );
        return ExitCode::from(super::exit::OUTPUT);
    }
    let written = if args.force {
        super::write_atomic(output, &image)
    } else if output.symlink_metadata().is_ok() {
        Err(format!(
            "{} exists (pass --force to replace it)",
            output.display()
        ))
    } else {
        write_new(output, &image)
    };
    if let Err(error) = written {
        eprintln!("build198x-adf mutate: {error}");
        return ExitCode::from(super::exit::OUTPUT);
    }
    let destination_hash = sha256_hex(&image);
    let Change {
        block,
        offset,
        old,
        new,
    } = change;
    let (name, input, output) = (mutation.name, &args.input, &args.output);
    match format {
        Format::Text => {
            let path = args
                .path
                .as_deref()
                .map(|p| format!("path {p}, "))
                .unwrap_or_default();
            let repaired = if mutation.checksum_repaired {
                "yes"
            } else {
                "no"
            };
            println!(
                "{name}: {input} -> {output}\n{path}block {block}, image byte offset {offset}, \
                 0x{old:08x} -> 0x{new:08x}, checksum repaired: {repaired}\n\
                 source SHA-256: {source_hash}\ndestination SHA-256: {destination_hash}"
            );
        }
        Format::Json => {
            let path = args
                .path
                .as_deref()
                .map_or_else(|| "null".to_owned(), |p| format!("\"{}\"", json_escape(p)));
            println!(
                "{{\"tool\":\"adf\",\"command\":\"mutate\",\"mutation\":\"{name}\",\
                 \"input\":\"{}\",\"output\":\"{}\",\"path\":{path},\"block\":{block},\
                 \"byte_offset\":{offset},\"old_value\":{old},\"new_value\":{new},\
                 \"checksum_repaired\":{},\"source_sha256\":\"{source_hash}\",\
                 \"destination_sha256\":\"{destination_hash}\"}}",
                json_escape(input),
                json_escape(output),
                mutation.checksum_repaired,
            );
        }
    }
    ExitCode::SUCCESS
}

/// Damage `image` as `mutation` names, then prove it fails where intended.
/// Damage `image` as `mutation` names. A source that can't be opened or
/// fails verification is an input error; a sound source the fixture can't be
/// made from is a build error.
fn mutate(
    image: &mut [u8],
    mutation: &Mutation,
    path: Option<&str>,
) -> Result<Change, (u8, String)> {
    let input = |message: String| (super::exit::INPUT, message);
    let disk = Disk::open(image).map_err(|error| input(error.to_string()))?;
    disk.verify()
        .map_err(|error| input(format!("source failed verification: {error}")))?;
    mutate_sound(image, mutation, path).map_err(|message| (super::exit::BUILD, message))
}

fn mutate_sound(
    image: &mut [u8],
    mutation: &Mutation,
    path: Option<&str>,
) -> Result<Change, String> {
    let change = (mutation.apply)(image, path)?;
    let fixture = Disk::open(image).map_err(|error| error.to_string())?;
    match fixture.verify() {
        Err(Error::Corrupt { what }) if what == mutation.verify => {}
        Err(error) => return Err(format!("fixture failed at an unexpected layer: {error}")),
        Ok(()) => {
            return Err(format!(
                "source is unsuitable for a {} fixture",
                mutation.name
            ));
        }
    }
    let mut found: Vec<String> = fixture.check().problems.iter().map(problem_kind).collect();
    found.sort();
    let mut expected: Vec<String> = mutation.problems.iter().map(|p| (*p).to_owned()).collect();
    expected.sort();
    if found != expected {
        return Err(format!(
            "fixture fails more than the named structure: check reports {}",
            found.join(", ")
        ));
    }
    Ok(change)
}

/// A problem's category, without the block numbers and paths that vary by disk.
fn problem_kind(problem: &Problem) -> String {
    match problem {
        Problem::BootChecksum => "boot checksum".to_owned(),
        Problem::Checksum { what, .. } => format!("checksum ({what})"),
        Problem::BlockOutOfRange { what, .. } => format!("block out of range ({what})"),
        Problem::Cycle { what, .. } => format!("cycle ({what})"),
        Problem::ShortFile { .. } => "short file".to_owned(),
        Problem::LongFile { .. } => "long file".to_owned(),
        Problem::InvalidField { field, .. } => format!("invalid field ({field})"),
        Problem::DataChainMismatch { .. } => "data chain mismatch".to_owned(),
        Problem::DuplicateOwnership { .. } => "duplicate ownership".to_owned(),
        Problem::BitmapInvalid { .. } => "bitmap invalid".to_owned(),
        Problem::BitmapTailFree { .. } => "bitmap tail free".to_owned(),
        Problem::UnknownEntry { .. } => "unknown entry".to_owned(),
        Problem::AllocatedButFree { .. } => "allocated but free".to_owned(),
        Problem::UsedButUnreachable { .. } => "used but unreachable".to_owned(),
        other => format!("other ({other})"),
    }
}

fn boot_checksum(image: &mut [u8], _: Option<&str>) -> Result<Change, String> {
    // AmigaDOS stores the boot checksum in longword 1 of block 0.
    flip_low_bit(image, 0, 4)
}

fn root_checksum(image: &mut [u8], _: Option<&str>) -> Result<Change, String> {
    // A header-style block keeps its checksum in longword 5.
    let root = Disk::open(image)
        .map_err(|error| error.to_string())?
        .geometry()
        .root_block();
    flip_low_bit(image, root, 20)
}

fn bitmap_checksum(image: &mut [u8], _: Option<&str>) -> Result<Change, String> {
    // A bitmap block keeps its checksum in longword 0.
    let bitmap = first_bitmap(image)?;
    flip_low_bit(image, bitmap, 0)
}

fn bitmap_free(image: &mut [u8], path: Option<&str>) -> Result<Change, String> {
    let header = header_block(image, path)?;
    let bitmaps = Disk::open(image)
        .and_then(|disk| disk.volume_provenance())
        .map_err(|error| error.to_string())?
        .bitmap_blocks;
    // A set bit offers the block as free; the first tracked block is block 2.
    let index = header - RESERVED_BLOCKS;
    let bitmap = *bitmaps
        .get((index / BITMAP_BITS) as usize)
        .ok_or("the bitmap does not reach the selected header block")?;
    let within = index % BITMAP_BITS;
    let offset = bitmap as usize * BLOCK_BYTES + 4 + 4 * (within / 32) as usize;
    let old = read_u32(image, offset);
    let new = old | (1 << (within % 32));
    if new == old {
        return Err("the selected header block is already marked free".to_owned());
    }
    write_u32(image, offset, new);
    repair_checksum(image, bitmap, 0);
    Ok(Change {
        block: bitmap,
        offset,
        old,
        new,
    })
}

fn header_checksum(image: &mut [u8], path: Option<&str>) -> Result<Change, String> {
    let header = entry_block(image, path)?;
    flip_low_bit(image, header, 20)
}

fn hash_chain_loop(image: &mut [u8], path: Option<&str>) -> Result<Change, String> {
    let header = entry_block(image, path)?;
    relink_hash_chain(image, header, header)
}

fn hash_chain_range(image: &mut [u8], path: Option<&str>) -> Result<Change, String> {
    let header = entry_block(image, path)?;
    let blocks = u32::try_from(image.len() / BLOCK_BYTES)
        .map_err(|_| "the image is too large for a block pointer".to_owned())?;
    relink_hash_chain(image, header, blocks)
}

/// Point an entry's hash-chain link (the fourth longword from the end of its
/// header) at `target`, then repair the header checksum.
///
/// Only the last entry in a chain is accepted: replacing a non-zero link
/// would also cut off the entries after it, a second fault in another layer.
fn relink_hash_chain(image: &mut [u8], header: u32, target: u32) -> Result<Change, String> {
    let offset = header as usize * BLOCK_BYTES + BLOCK_BYTES - 16;
    let old = read_u32(image, offset);
    if old != 0 {
        return Err(format!(
            "the selected entry's hash chain continues to block {old}; \
             select the last entry in that chain"
        ));
    }
    write_u32(image, offset, target);
    repair_checksum(image, header, 20);
    Ok(Change {
        block: header,
        offset,
        old,
        new: target,
    })
}

// OFS data blocks: type, header key, sequence number, data size, next data
// block and checksum occupy the first six longwords.
const DATA_HEADER_KEY: usize = 4;
const DATA_SEQUENCE: usize = 8;
const DATA_NEXT: usize = 16;
const DATA_CHECKSUM: usize = 20;

fn data_checksum(image: &mut [u8], path: Option<&str>) -> Result<Change, String> {
    let (_, data) = ofs_data(image, path, 1)?;
    flip_low_bit(image, data[0], DATA_CHECKSUM)
}

fn data_owner(image: &mut [u8], path: Option<&str>) -> Result<Change, String> {
    let (_, data) = ofs_data(image, path, 1)?;
    // Name the root as owner: a real header block, but not this file's.
    let root = Disk::open(image)
        .map_err(|error| error.to_string())?
        .geometry()
        .root_block();
    set_field(image, data[0], DATA_HEADER_KEY, |_| root)
}

fn data_sequence(image: &mut [u8], path: Option<&str>) -> Result<Change, String> {
    let (_, data) = ofs_data(image, path, 1)?;
    set_field(image, data[0], DATA_SEQUENCE, |old| old.wrapping_add(1))
}

fn data_next(image: &mut [u8], path: Option<&str>) -> Result<Change, String> {
    let (_, data) = ofs_data(image, path, 2)?;
    set_field(image, data[0], DATA_NEXT, |_| 0)
}

/// The OFS data blocks of the file `path` names, in sequence order, refusing
/// a file with fewer than `at_least` of them.
fn ofs_data(image: &[u8], path: Option<&str>, at_least: usize) -> Result<(u32, Vec<u32>), String> {
    let path = path.ok_or("this mutation needs --path")?;
    let disk = Disk::open(image).map_err(|error| error.to_string())?;
    if disk.filesystem() != FileSystem::Ofs {
        return Err(
            "data-block mutations need an OFS disk; FFS data blocks carry no header".to_owned(),
        );
    }
    let file = disk
        .inspect(path)
        .map_err(|error| error.to_string())?
        .file
        .ok_or_else(|| format!("{path} is a directory; select a file"))?;
    let blocks: Vec<u32> = file.ofs_data_chain.iter().map(|d| d.block).collect();
    if blocks.len() < at_least {
        return Err(format!(
            "{path} has {} data block(s); this mutation needs at least {at_least}",
            blocks.len()
        ));
    }
    Ok((file.header_block, blocks))
}

/// An extension block's link to the next one: the second longword from the end.
const EXTENSION_NEXT: usize = BLOCK_BYTES - 8;

fn extension_checksum(image: &mut [u8], path: Option<&str>) -> Result<Change, String> {
    let last = last_extension(image, path)?;
    flip_low_bit(image, last, 20)
}

fn extension_loop(image: &mut [u8], path: Option<&str>) -> Result<Change, String> {
    let last = last_extension(image, path)?;
    set_field(image, last, EXTENSION_NEXT, |_| last)
}

fn extension_range(image: &mut [u8], path: Option<&str>) -> Result<Change, String> {
    let last = last_extension(image, path)?;
    let blocks = u32::try_from(image.len() / BLOCK_BYTES)
        .map_err(|_| "the image is too large for a block pointer".to_owned())?;
    set_field(image, last, EXTENSION_NEXT, |_| blocks)
}

/// The last extension block of the file `path` names. Damaging the last one
/// means no later extension block is cut off.
fn last_extension(image: &[u8], path: Option<&str>) -> Result<u32, String> {
    let path = path.ok_or("this mutation needs --path")?;
    let disk = Disk::open(image).map_err(|error| error.to_string())?;
    let file = disk
        .inspect(path)
        .map_err(|error| error.to_string())?
        .file
        .ok_or_else(|| format!("{path} is a directory; select a file"))?;
    file.extension_blocks
        .last()
        .copied()
        .ok_or_else(|| format!("{path} has no extension block; it needs more than 72 data blocks"))
}

/// Replace one longword of a header-style block and repair its checksum.
fn set_field(
    image: &mut [u8],
    block: u32,
    field: usize,
    change: impl FnOnce(u32) -> u32,
) -> Result<Change, String> {
    let offset = block as usize * BLOCK_BYTES + field;
    let old = read_u32(image, offset);
    let new = change(old);
    if new == old {
        return Err(format!("block {block} already holds that value"));
    }
    write_u32(image, offset, new);
    repair_checksum(image, block, 20);
    Ok(Change {
        block,
        offset,
        old,
        new,
    })
}

/// The header block of the file or directory `path` names; the root is refused.
fn entry_block(image: &[u8], path: Option<&str>) -> Result<u32, String> {
    let path = path.ok_or("this mutation needs --path")?;
    let disk = Disk::open(image).map_err(|error| error.to_string())?;
    let provenance = disk.inspect(path).map_err(|error| error.to_string())?;
    provenance
        .components
        .last()
        .map(|c| c.header_block)
        .ok_or_else(|| "select a file or directory, not the root".to_owned())
}

/// The header block `path` names. An empty path or `/` names the root.
fn header_block(image: &[u8], path: Option<&str>) -> Result<u32, String> {
    let path = path.ok_or("this mutation needs --path")?;
    let disk = Disk::open(image).map_err(|error| error.to_string())?;
    let provenance = disk.inspect(path).map_err(|error| error.to_string())?;
    Ok(provenance
        .components
        .last()
        .map_or_else(|| disk.geometry().root_block(), |c| c.header_block))
}

fn first_bitmap(image: &[u8]) -> Result<u32, String> {
    Disk::open(image)
        .and_then(|disk| disk.volume_provenance())
        .map_err(|error| error.to_string())?
        .bitmap_blocks
        .first()
        .copied()
        .ok_or_else(|| "the volume names no bitmap block".to_owned())
}

fn flip_low_bit(image: &mut [u8], block: u32, field: usize) -> Result<Change, String> {
    let offset = block as usize * BLOCK_BYTES + field;
    if offset + 4 > image.len() {
        return Err(format!("block {block} lies outside the image"));
    }
    let old = read_u32(image, offset);
    let new = old ^ 1;
    write_u32(image, offset, new);
    Ok(Change {
        block,
        offset,
        old,
        new,
    })
}

/// Rewrite a block's checksum so its longwords sum to zero, as AmigaDOS
/// requires of every header, extension, data and bitmap block.
fn repair_checksum(image: &mut [u8], block: u32, field: usize) {
    let start = block as usize * BLOCK_BYTES;
    let sum = (start..start + BLOCK_BYTES)
        .step_by(4)
        .filter(|&at| at != start + field)
        .fold(0u32, |sum, at| sum.wrapping_add(read_u32(image, at)));
    write_u32(image, start + field, sum.wrapping_neg());
}

fn read_u32(image: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes([
        image[offset],
        image[offset + 1],
        image[offset + 2],
        image[offset + 3],
    ])
}

fn write_u32(image: &mut [u8], offset: usize, value: u32) {
    image[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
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

#[cfg(test)]
mod tests {
    use super::*;
    use format198x_commodore_amiga_adf::{FileSystem, Volume};

    #[test]
    fn the_oracle_refuses_a_fault_that_lands_at_another_layer() {
        let source = Volume::new("Fixture", FileSystem::Ofs)
            .build()
            .expect("source image");
        let honest = MUTATIONS
            .iter()
            .find(|m| m.name == "bitmap-checksum")
            .expect("bitmap-checksum is listed");
        let mut image = source.clone();
        assert!(mutate(&mut image, honest, None).is_ok());

        let wrong_problems = Mutation {
            problems: &["allocated but free"],
            ..*honest
        };
        let mut image = source.clone();
        let (code, error) = mutate(&mut image, &wrong_problems, None)
            .err()
            .unwrap_or_default();
        assert_eq!(code, crate::exit::BUILD, "{error}");
        assert!(error.contains("check reports checksum (bitmap)"), "{error}");

        let wrong_reason = Mutation {
            verify: "root checksum",
            ..*honest
        };
        let mut image = source;
        let (code, error) = mutate(&mut image, &wrong_reason, None)
            .err()
            .unwrap_or_default();
        assert_eq!(code, crate::exit::BUILD, "{error}");
        assert!(error.contains("unexpected layer"), "{error}");
    }
}
