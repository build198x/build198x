//! Master a BBC Micro program tape (`build198x tape --machine
//! acorn-bbc-micro`): one machine-code file, in the cassette format MOS
//! itself writes, so `*RUN` loads and starts it on an unmodified machine.
//!
//! The cassette layout and the UEF container belong to
//! `format198x-acorn-uef`. This module checks that the program fits between
//! MOS's workspace and the screen. A BASIC listing takes the other route,
//! [`crate::basic`], and is started with `CHAIN`.

use crate::basic::{Error, bbc_tape_name};
use format198x_acorn_uef::{Uef, cassette::CassetteFile};

/// The lowest address a program can load at: MOS and the cassette system use
/// the RAM below (*The Advanced User Guide for the BBC Micro*, chapter 11).
pub const RAM_START: u32 = 0x0e00;

/// One past the last address a program can load at: the MODE 7 screen, which
/// a BBC Micro starts in and which shows the loading messages.
pub const RAM_END: u32 = 0x7c00;

/// Bytes in a cassette block.
const BLOCK_LENGTH: usize = 256;

/// The top half of each address in the header. It sends the file to the BBC
/// Micro's own memory, not to a second processor's (OSBYTE 130).
const IO_PROCESSOR: u32 = 0xffff_0000;

/// What to put on the tape.
#[derive(Debug, Clone, Copy)]
pub struct Options<'a> {
    /// The assembled program.
    pub code: &'a [u8],
    /// Where it loads.
    pub load_address: u16,
    /// Where it starts; `None` for the load address.
    pub entry: Option<u16>,
    /// Its name on the tape: 1 to 10 characters.
    pub name: &'a str,
}

/// A mastered tape and what went onto it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// The `.uef` bytes.
    pub bytes: Vec<u8>,
    /// Where the program starts.
    pub entry: u16,
    /// How many blocks of up to 256 bytes the program fills.
    pub blocks: usize,
}

/// Compose the tape.
///
/// # Errors
/// Refuses an empty program, one outside the RAM a tape can load into, an
/// entry outside the program, and a name `*RUN` could not look for.
pub fn build(options: &Options<'_>) -> Result<Built, Error> {
    let length = options.code.len();
    if length == 0 {
        return Err(Error::input(0, "the CODE is empty"));
    }
    let load = u32::from(options.load_address);
    let end = load.saturating_add(u32::try_from(length).unwrap_or(u32::MAX));
    if load < RAM_START || end > RAM_END {
        return Err(Error::build(format!(
            "{length} bytes of CODE at {load} end at {}; a BBC Micro program loaded from tape must lie within {RAM_START}–{}",
            end - 1,
            RAM_END - 1
        )));
    }
    let entry = options.entry.unwrap_or(options.load_address);
    if u32::from(entry) < load || u32::from(entry) >= end {
        return Err(Error::argument(format!(
            "entry {entry} is outside the CODE, which occupies {load}–{}",
            end - 1
        )));
    }
    if options.name.is_empty() || bbc_tape_name(options.name) != options.name {
        return Err(Error::argument(format!(
            "tape name `{}` must be 1 to 10 plain ASCII characters, without spaces, quotes or `|`",
            options.name
        )));
    }
    let mut tape = Uef::new(10, 0);
    tape.chunks = CassetteFile {
        name: options.name.to_owned(),
        load_address: IO_PROCESSOR | load,
        execution_address: IO_PROCESSOR | u32::from(entry),
        locked: false,
        data: options.code.to_vec(),
    }
    .to_chunks()
    .map_err(|e| Error::build(e.to_string()))?;
    Ok(Built {
        bytes: tape.encode().map_err(|e| Error::build(e.to_string()))?,
        entry,
        blocks: length.div_ceil(BLOCK_LENGTH),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(code: &[u8]) -> Options<'_> {
        Options {
            code,
            load_address: 0x1900,
            entry: None,
            name: "GAME",
        }
    }

    #[test]
    fn the_tape_holds_the_file_the_cassette_crate_reads_back() {
        let code: Vec<u8> = (0..700u32).map(|i| (i % 251) as u8).collect();
        let mut o = options(&code);
        o.entry = Some(0x1903);
        let built = build(&o).unwrap();
        assert_eq!((built.blocks, built.entry), (3, 0x1903));
        let tape = Uef::parse(&built.bytes).unwrap();
        let file = CassetteFile {
            name: "GAME".to_owned(),
            load_address: 0xffff_1900,
            execution_address: 0xffff_1903,
            locked: false,
            data: code,
        };
        assert_eq!(CassetteFile::read_all(&tape.chunks), Ok(vec![file]));
    }

    #[test]
    fn a_program_must_fit_between_the_workspace_and_the_screen() {
        let all = vec![0; 0x6e00];
        let mut o = options(&all);
        o.load_address = 0x0e00;
        assert_eq!(
            build(&o).unwrap().blocks,
            110,
            "&0E00 to &7BFF fits exactly"
        );
        o.load_address = 0x0e01;
        assert!(build(&o).unwrap_err().message.contains("3584–31743"));
        let mut o = options(&[0x60]);
        for (load, ok) in [
            (0x0dff, false),
            (0x0e00, true),
            (0x7bff, true),
            (0x7c00, false),
            (0xffff, false),
        ] {
            o.load_address = load;
            assert_eq!(build(&o).is_ok(), ok, "{load:#x}");
        }
        assert!(build(&options(&[])).unwrap_err().message.contains("empty"));
    }

    #[test]
    fn the_entry_must_be_inside_the_code() {
        for (entry, ok) in [
            (0x18ff, false),
            (0x1900, true),
            (0x1901, true),
            (0x1902, false),
        ] {
            let mut o = options(&[0xea, 0x60]);
            o.entry = Some(entry);
            assert_eq!(build(&o).is_ok(), ok, "{entry:#x}");
        }
    }

    #[test]
    fn a_name_must_be_one_run_can_look_for() {
        let mut o = options(&[0x60]);
        for (name, ok) in [
            ("G", true),
            ("TENLETTERS", true),
            ("", false),
            ("ELEVENCHARS", false),
            ("MY GAME", false),
            ("A\"B", false),
            ("A|B", false),
            ("CAF\u{c9}", false),
        ] {
            o.name = name;
            assert_eq!(build(&o).is_ok(), ok, "{name}");
        }
    }
}
