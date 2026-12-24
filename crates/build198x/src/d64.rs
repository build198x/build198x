//! Master a C64 or VIC-20 disk whose program `LOAD"*",8` and `RUN` start
//! (`build198x d64`).
//!
//! The disk layout belongs to `format198x-commodore-c64-d64`, and the loader
//! that a disk may need to `c64` and `vic20`. This module names the files.

use crate::basic::Error;
use crate::c64::{CODE_NAME, File, Files, Program, Screen, files};
use crate::vic20::{self, Memory};
use format198x_commodore_c64_d64::{D64Program, master};

/// The first file's name, and the disk's, unless told otherwise.
pub const DEFAULT_NAME: &str = "GAME";

/// The disk's id. A 1541 compares ids to notice a changed disk, and one disk
/// is all this makes.
const DISK_ID: &str = "19";

/// A mastered disk and what went onto it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// The `.d64` bytes.
    pub bytes: Vec<u8>,
    /// The files, in order, with their lengths including the load address.
    pub files: Vec<(String, usize)>,
}

/// Compose the disk. `name` is the first file's and the disk's.
///
/// # Errors
/// Refuses whatever [`files`] does, and a name that isn't up to 16 capitals,
/// digits, spaces, full stops and hyphens.
pub fn build(
    program: &Program<'_>,
    screen: Option<&Screen<'_>>,
    name: &str,
) -> Result<Built, Error> {
    check_name(name)?;
    compose(files(program, screen)?, name)
}

/// Compose a disk for a VIC-20, which reads the same disks.
///
/// # Errors
/// Refuses whatever [`vic20::files`] does, and a name [`build`] would.
pub fn build_vic_20(program: &Program<'_>, memory: Memory, name: &str) -> Result<Built, Error> {
    check_name(name)?;
    compose(vic20::files(program, memory)?, name)
}

fn check_name(name: &str) -> Result<(), Error> {
    let allowed = |b: u8| b.is_ascii_uppercase() || b.is_ascii_digit() || b" .-".contains(&b);
    if name.is_empty() || name.len() > 16 || name.trim() != name || !name.bytes().all(allowed) {
        return Err(Error::argument(format!(
            "disk name `{name}` must be 1 to 16 capital letters, digits, spaces, full stops and hyphens"
        )));
    }
    Ok(())
}

fn compose(files: Files, name: &str) -> Result<Built, Error> {
    if files.code.is_some() && name == CODE_NAME {
        return Err(Error::argument(format!(
            "disk name `{name}` is one the loader uses"
        )));
    }
    let on_disk: Vec<D64Program> = [(name, Some(files.first)), (CODE_NAME, files.code)]
        .into_iter()
        .filter_map(|(name, file)| {
            let File { load_address, data } = file?;
            Some(D64Program {
                name: name.to_owned(),
                data: [&load_address.to_le_bytes()[..], &data].concat(),
                // The crate works this out.
                blocks: 0,
            })
        })
        .collect();
    Ok(Built {
        bytes: master(name, DISK_ID, &on_disk).map_err(|e| Error::build(e.to_string()))?,
        files: (on_disk.into_iter())
            .map(|f| (f.name, f.data.len()))
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use format198x_commodore_c64_d64::{extract_first_prg, parse_directory};

    const CODE: Program<'_> = Program::Code {
        code: &[0x60],
        load_address: 0xc000,
        entry: None,
    };

    #[test]
    fn the_first_file_is_the_one_run_starts() {
        let built = build(&Program::Basic("10 PRINT\n"), None, "MY GAME").unwrap();
        let first = extract_first_prg(&built.bytes).unwrap();
        assert_eq!(first.name, "MY GAME");
        assert_eq!(first.data[..2], [0x01, 0x08]);
        assert_eq!(built.files, [("MY GAME".to_owned(), first.data.len())]);
        assert_eq!(parse_directory(&built.bytes).unwrap().disk_name, "MY GAME");

        let built = build(&CODE, None, "GAME").unwrap();
        let names: Vec<_> = parse_directory(&built.bytes).unwrap().entries;
        let names: Vec<_> = names.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["GAME", "CODE"]);
        assert_eq!(built.files[1], ("CODE".to_owned(), 3));
    }

    #[test]
    fn names_are_ones_the_c64_can_show() {
        for (name, ok) in [
            ("A", true),
            ("ROCK-IT 2. GO", true),
            ("SIXTEEN LETTERS.", true),
            ("SEVENTEEN LETTERS", false),
            ("", false),
            ("game", false),
            (" GAME", false),
            ("GAME*", false),
        ] {
            assert_eq!(build(&CODE, None, name).is_ok(), ok, "{name}");
        }
        assert!(build(&CODE, None, "CODE").is_err());
        assert!(build(&Program::Basic("10 END\n"), None, "CODE").is_ok());
    }
}
