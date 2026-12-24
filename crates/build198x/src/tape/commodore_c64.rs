//! Master a C64 program tape (`build198x tape --machine commodore-c64`), in
//! the format the C64's own KERNAL writes, so SHIFT and RUN/STOP load and
//! start it on an unmodified machine.
//!
//! It is one file if `RUN` can start the program, and otherwise a small loader
//! and then the program. There is no loading screen: the KERNAL blanks the
//! picture whenever it reads a tape.
//!
//! The cassette layout belongs to `format198x-commodore-cassette`, the `.tap`
//! container to `format198x-commodore-c64-tap`, and the loader to
//! [`c64`](crate::c64). This module joins them.

use crate::basic::Error;
use crate::c64::{CODE_NAME, File, Files, Program, RAM_END, files};
use format198x_commodore_c64_tap::{TapImage, TapSystem, TapVideo, encode_tap};
use format198x_commodore_cassette::{Program as TapeFile, ProgramKind, Timing};

/// The most characters a name can have. The header holds more, but the KERNAL
/// shows only these.
pub const NAME_LENGTH: usize = 16;

/// The BASIC ROM. The KERNAL reads a tape's program back to check it, and
/// here it would read the ROM.
const BASIC_ROM: core::ops::Range<u32> = 0xa000..0xc000;

/// A mastered tape and what went onto it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// The `.tap` bytes.
    pub bytes: Vec<u8>,
    /// The files, in order, with their load addresses and lengths.
    pub files: Vec<(String, u16, usize)>,
}

/// Refuse a name that isn't up to 16 capitals, digits, spaces, full stops and
/// hyphens.
pub(super) fn check_name(name: &str) -> Result<(), Error> {
    let allowed = |b: u8| b.is_ascii_uppercase() || b.is_ascii_digit() || b" .-".contains(&b);
    if name.is_empty()
        || name.len() > NAME_LENGTH
        || name.trim() != name
        || !name.bytes().all(allowed)
    {
        return Err(Error::argument(format!(
            "tape name `{name}` must be 1 to {NAME_LENGTH} capital letters, digits, spaces, full stops and hyphens"
        )));
    }
    Ok(())
}

/// Compose the tape. `name` is the first file's.
///
/// # Errors
/// Refuses whatever [`files`] does, a program that loads beneath the BASIC
/// ROM, and a name that isn't up to 16 capitals, digits, spaces, full stops
/// and hyphens.
pub fn build(program: &Program<'_>, name: &str) -> Result<Built, Error> {
    check_name(name)?;
    if let Program::Code {
        code, load_address, ..
    } = *program
    {
        let load = u32::from(load_address);
        let end = load.saturating_add(u32::try_from(code.len()).unwrap_or(u32::MAX));
        if load < BASIC_ROM.end && end > BASIC_ROM.start && end <= RAM_END {
            return Err(Error::build(format!(
                "{} bytes of CODE at {load} end at {}, and a tape can't load {}–{}: the C64 checks what it loaded, and reads its BASIC ROM there",
                code.len(),
                end - 1,
                BASIC_ROM.start,
                BASIC_ROM.end - 1
            )));
        }
    }
    let files = files(program, None)?;
    record(files, name, &Timing::C64_PAL, TapSystem::C64)
}

/// Record the files on a tape for one machine, at its European speed.
pub(super) fn record(
    files: Files,
    name: &str,
    timing: &Timing,
    system: TapSystem,
) -> Result<Built, Error> {
    let on_tape = [(name, Some(files.first)), (CODE_NAME, files.code)];
    let mut pulses = Vec::new();
    let mut listed = Vec::new();
    for (name, file) in on_tape {
        let Some(File { load_address, data }) = file else {
            continue;
        };
        listed.push((name.to_owned(), load_address, data.len()));
        let file = TapeFile {
            kind: ProgramKind::Relocatable,
            name: name.as_bytes().to_vec(),
            load_address,
            data,
        };
        let file = file.to_pulses(timing);
        pulses.extend(file.map_err(|e| Error::build(e.to_string()))?);
    }
    let image = TapImage {
        version: 1,
        system,
        video: TapVideo::Pal,
        pulses,
    };
    Ok(Built {
        bytes: encode_tap(&image).map_err(|e| Error::build(e.to_string()))?,
        files: listed,
    })
}

/// A name [`build`] accepts, made from a file's: its first 16 characters in
/// capitals, with a hyphen for each one that isn't allowed.
#[must_use]
pub fn tape_name(stem: &str) -> String {
    let name: String = (stem.chars().take(NAME_LENGTH))
        .map(|c| match c.to_ascii_uppercase() {
            c @ ('A'..='Z' | '0'..='9' | ' ' | '.' | '-') => c,
            _ => '-',
        })
        .collect();
    match name.trim() {
        "" => "GAME".to_owned(),
        name => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use format198x_commodore_c64_tap::parse_tap;

    fn code(code: &[u8], load_address: u16, entry: Option<u16>) -> Program<'_> {
        Program::Code {
            code,
            load_address,
            entry,
        }
    }

    fn on_tape(built: &Built) -> Vec<TapeFile> {
        let pulses = parse_tap(&built.bytes).unwrap().pulses;
        let files = TapeFile::read_all(&pulses);
        files.into_iter().map(Result::unwrap).collect()
    }

    #[test]
    fn a_listing_is_the_file_save_writes() {
        let built = build(&Program::Basic("10 PRINT\n"), "MY GAME").unwrap();
        let [file] = &on_tape(&built)[..] else {
            panic!("one file");
        };
        assert_eq!(file.kind, ProgramKind::Relocatable);
        assert_eq!(
            (&file.name[..], file.load_address),
            (&b"MY GAME"[..], 0x0801)
        );
        assert_eq!(file.data, [0x07, 0x08, 10, 0, 0x99, 0, 0, 0]);
        assert_eq!(built.files, [("MY GAME".to_owned(), 0x0801, 8)]);
    }

    #[test]
    fn a_program_run_cannot_start_follows_a_loader() {
        let built = build(&code(&[0x60], 0xc000, None), "GAME").unwrap();
        let files = on_tape(&built);
        assert_eq!(files.len(), 2);
        assert_eq!(
            (&files[0].name[..], files[0].load_address),
            (&b"GAME"[..], 0x0801)
        );
        assert_eq!(
            (&files[1].name[..], files[1].load_address),
            (&b"CODE"[..], 0xc000)
        );
        assert_eq!(files[1].data, [0x60]);
    }

    #[test]
    fn nothing_loads_beneath_the_basic_rom() {
        let all = vec![0; 0x8000];
        let at = |load, length: usize| {
            let program = code(&all[..length], load, None);
            build(&program, "GAME").map(|_| ()).map_err(|e| e.message)
        };
        assert!(at(0x2000, 0x8000).is_ok(), "up to the ROM");
        assert!(at(0x2001, 0x8000).unwrap_err().contains("BASIC ROM"));
        assert!(at(0xbfff, 1).unwrap_err().contains("BASIC ROM"));
        assert!(at(0xc000, 0x1000).is_ok(), "above it");
        assert!(at(0xc000, 0x1001).unwrap_err().contains("2049–53247"));
    }

    #[test]
    fn a_file_name_becomes_one_the_c64_can_show() {
        for (stem, name) in [
            ("my_game", "MY-GAME"),
            ("a name that is far too long", "A NAME THAT IS F"),
            ("fifteen letters s", "FIFTEEN LETTERS"),
            ("\u{e9}", "-"),
            ("", "GAME"),
        ] {
            assert_eq!(tape_name(stem), name);
            assert!(build(&Program::Basic("10 END\n"), name).is_ok());
        }
        for name in ["", "game", " GAME", "GAME*", "SEVENTEEN LETTERS"] {
            assert!(build(&Program::Basic("10 END\n"), name).is_err(), "{name}");
        }
    }
}
