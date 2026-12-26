//! `build198x basic`: a numbered BASIC listing to the file its machine loads
//! (opened by `decisions/demand-gate-basic.md`).
//!
//! - **ZX Spectrum:** a ROM header and data block pair (TAP), auto-running
//!   from the program's first line unless asked not to.
//! - **Commodore 64:** a PRG at `$0801`, which the tokeniser already emits.
//! - **VIC-20:** the same, where its BASIC starts with the RAM fitted.
//! - **BBC Micro:** a UEF tape holding the file BASIC's own SAVE would write.
//! - **Amstrad CPC:** a CDT tape holding the file `SAVE"name"` would write, or
//!   the plain-text one `SAVE"name",A` would ([`build_ascii`]).
//! - **MSX:** a CAS tape holding the file `CSAVE` would write, or the
//!   plain-text one `SAVE"CAS:"` would. [`build_msx`] also writes it as sound.
//!
//! The tokenisers are the Format198x dialect crates; this module only picks
//! the dialect and the container for a machine. [`Machine`] is the one list
//! a new machine is added to.

pub mod lint;

use crate::c64::Program;
use crate::tape::{amstrad_cpc, commodore_c64, commodore_vic_20, microsoft_msx1};
use crate::vic20::{self, Memory};
use format198x_acorn_uef::{Uef, cassette::CassetteFile};
pub use format198x_amstrad_cpc_bas::Basic as CpcBasic;
use format198x_amstrad_cpc_cassette as cpc_tape;
use format198x_microsoft_msx_cassette::Contents;
use format198x_sinclair_zx_spectrum_tap::{Header, HeaderKind, TapBlock, encode};

/// The auto-start line the Spectrum ROM reads as "do not run": any value of
/// 32768 or more.
const NO_AUTORUN: u16 = 32768;

/// The addresses BASIC II's SAVE gives a program on a Model B with no disc
/// system: `PAGE`, where it loads, and BASIC's own entry point. The top half
/// of each says the file belongs to the machine itself, not a second
/// processor. They match a tape the machine saved.
const BBC_LOAD: u32 = 0xFFFF_0E00;
const BBC_EXECUTION: u32 = 0xFFFF_8023;

/// Where Locomotive BASIC keeps a program, and so the address `SAVE` gives it.
pub(crate) const CPC_LOAD: u16 = 0x0170;

/// The address in each header of a plain-text file: the CPC464's cassette
/// output buffer, which is where the ROM saved the text from. It matches a
/// tape the machine saved, and nothing loads text by address.
const CPC_TEXT_BUFFER: u16 = 0xA380;

/// A machine the verb builds for. Each has one container, and one BASIC
/// except where the variant names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Machine {
    /// 48K Spectrum BASIC, written as a `.tap`.
    SinclairZxSpectrum,
    /// Commodore BASIC V2, written as a `.prg`.
    CommodoreC64,
    /// Commodore BASIC V2 on a VIC-20 with this much RAM added, written as a
    /// `.prg`.
    CommodoreVic20(Memory),
    /// BBC BASIC II on a Model B, written as a `.uef` tape.
    AcornBbcMicro,
    /// Locomotive BASIC, written as a `.cdt` tape. BASIC 1.0 is the CPC464's,
    /// and 1.1 the CPC664's and CPC6128's.
    AmstradCpc(CpcBasic),
    /// MSX BASIC, written as a `.cas` tape. It is the same on every MSX.
    MicrosoftMsx1,
}

impl Machine {
    /// The machine a mediaspec198x id names, or `None` for an id this verb
    /// does not build for. The CPC comes with BASIC 1.0, which every model
    /// runs; [`Machine::with_dialect`] picks another.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "sinclair-zx-spectrum" => Some(Self::SinclairZxSpectrum),
            "commodore-c64" => Some(Self::CommodoreC64),
            "commodore-vic-20" => Some(Self::CommodoreVic20(Memory::Unexpanded)),
            "acorn-bbc-micro" => Some(Self::AcornBbcMicro),
            "amstrad-cpc" => Some(Self::AmstradCpc(CpcBasic::V1_0)),
            "microsoft-msx1" => Some(Self::MicrosoftMsx1),
            _ => None,
        }
    }

    /// This machine with the BASIC `dialect` names, or `None` when it has no
    /// such choice. Only the CPC has one: `1.0` or `1.1`.
    #[must_use]
    pub fn with_dialect(self, dialect: &str) -> Option<Self> {
        match (self, dialect) {
            (Self::AmstradCpc(_), "1.0") => Some(Self::AmstradCpc(CpcBasic::V1_0)),
            (Self::AmstradCpc(_), "1.1") => Some(Self::AmstradCpc(CpcBasic::V1_1)),
            _ => None,
        }
    }

    /// This machine with the RAM a name such as `8k` means, or `None` when it
    /// has no such choice. Only the VIC-20 has one.
    #[must_use]
    pub fn with_ram(self, ram: &str) -> Option<Self> {
        match self {
            Self::CommodoreVic20(_) => Memory::from_name(ram).map(Self::CommodoreVic20),
            _ => None,
        }
    }

    /// The machine's mediaspec198x id.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::SinclairZxSpectrum => "sinclair-zx-spectrum",
            Self::CommodoreC64 => "commodore-c64",
            Self::CommodoreVic20(_) => "commodore-vic-20",
            Self::AcornBbcMicro => "acorn-bbc-micro",
            Self::AmstradCpc(_) => "amstrad-cpc",
            Self::MicrosoftMsx1 => "microsoft-msx1",
        }
    }

    /// The extension of the file the machine loads, without the dot.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::SinclairZxSpectrum => "tap",
            Self::CommodoreC64 | Self::CommodoreVic20(_) => "prg",
            Self::AcornBbcMicro => "uef",
            Self::AmstradCpc(_) => "cdt",
            Self::MicrosoftMsx1 => "cas",
        }
    }
}

/// A built program, ready to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// The output file's bytes.
    pub bytes: Vec<u8>,
    /// Numbered lines in the listing (blank lines are not counted).
    pub lines: usize,
    /// The program as the machine's BASIC stores it, without any container
    /// framing (the C64 load address, the TAP or UEF header and block
    /// framing).
    pub program: Vec<u8>,
    /// The length of `program`.
    pub program_length: usize,
    /// The line the program runs from when loaded, or `None` when it does not
    /// run by itself.
    pub autorun: Option<u16>,
}

/// Why a listing could not be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// 1-based source line, or 0 when the error is not about one line.
    pub line: usize,
    /// What is wrong, without the line number.
    pub message: String,
    /// Which kind of problem it is, so a command can choose its exit code.
    pub kind: Kind,
}

/// Which kind of problem stopped a build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An option's value is out of range or contradicts another option.
    Argument,
    /// A listing or other input can't be used as it is.
    Input,
    /// The inputs are usable, but the result doesn't fit.
    Build,
}

impl Error {
    /// A problem with an input, at `line` (0 when not about one line).
    #[must_use]
    pub fn input(line: usize, message: impl Into<String>) -> Self {
        Self {
            line,
            message: message.into(),
            kind: Kind::Input,
        }
    }

    /// A problem with an option's value.
    #[must_use]
    pub fn argument(message: impl Into<String>) -> Self {
        Self {
            line: 0,
            message: message.into(),
            kind: Kind::Argument,
        }
    }

    /// Usable inputs whose result doesn't fit.
    #[must_use]
    pub fn build(message: impl Into<String>) -> Self {
        Self {
            line: 0,
            message: message.into(),
            kind: Kind::Build,
        }
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.line == 0 {
            f.write_str(&self.message)
        } else {
            write!(f, "line {}: {}", self.line, self.message)
        }
    }
}

impl std::error::Error for Error {}

impl From<format198x_sinclair_zx_spectrum_bas::ListingError> for Error {
    fn from(e: format198x_sinclair_zx_spectrum_bas::ListingError) -> Self {
        Self::input(e.line, e.message)
    }
}

impl From<format198x_acorn_bbc_micro_bas::ListingError> for Error {
    fn from(e: format198x_acorn_bbc_micro_bas::ListingError) -> Self {
        Self::input(e.line, e.message)
    }
}

impl From<format198x_amstrad_cpc_bas::ListingError> for Error {
    fn from(e: format198x_amstrad_cpc_bas::ListingError) -> Self {
        Self::input(e.line, e.message)
    }
}

impl From<format198x_microsoft_msx_bas::ListingError> for Error {
    fn from(e: format198x_microsoft_msx_bas::ListingError) -> Self {
        Self::input(e.line, e.message)
    }
}

impl From<format198x_commodore_c64_bas::ListingError> for Error {
    fn from(e: format198x_commodore_c64_bas::ListingError) -> Self {
        Self::input(e.line, e.message)
    }
}

/// Tokenise one listing and package it for `machine`. `name` is the tape
/// header name, put through [`tape_name`] for the Spectrum,
/// [`bbc_tape_name`] for the BBC Micro, [`cpc_tape_name`] for the CPC and
/// [`microsoft_msx1::tape_name`] for the MSX.
/// `autorun` makes a Spectrum tape run
/// from the program's first line once loaded.
///
/// # Errors
/// Returns the tokeniser's error, which names the source line when there is
/// one.
pub fn build(machine: Machine, source: &str, name: &str, autorun: bool) -> Result<Built, Error> {
    let lines = source.lines().filter(|l| !l.trim().is_empty()).count();
    match machine {
        Machine::SinclairZxSpectrum => {
            let program = format198x_sinclair_zx_spectrum_bas::tokenise_listing(source)?;
            // The tokeniser caps a program at 36 KiB, so this cannot fail;
            // it is checked rather than cast all the same.
            let length = u16::try_from(program.bytes.len())
                .map_err(|_| Error::input(0, "BASIC program too large for a tape header"))?;
            // Each stored line starts with its number, big-endian; the
            // tokeniser refuses an empty program, so the first line exists.
            let first = match program.bytes.as_slice() {
                [hi, lo, ..] => u16::from_be_bytes([*hi, *lo]),
                _ => {
                    return Err(Error::input(0, "Enter at least one numbered BASIC line"));
                }
            };
            let start = if autorun { first } else { NO_AUTORUN };
            let bytes = encode(&[
                Header::new(HeaderKind::Program, &tape_name(name), length, start, length).block(),
                TapBlock::data(program.bytes.clone()),
            ])
            .map_err(|e| Error::build(e.to_string()))?;
            Ok(Built {
                bytes,
                lines,
                program: program.bytes,
                program_length: usize::from(length),
                autorun: autorun.then_some(first),
            })
        }
        Machine::CommodoreC64 => {
            let program = format198x_commodore_c64_bas::tokenise(source)?;
            let stored = program.bytes.get(2..).unwrap_or_default().to_vec();
            let program_length = stored.len();
            Ok(Built {
                bytes: program.bytes,
                lines,
                program: stored,
                program_length,
                autorun: None,
            })
        }
        Machine::CommodoreVic20(memory) => {
            let file = vic20::listing(source, memory)?;
            Ok(Built {
                bytes: [&file.load_address.to_le_bytes()[..], &file.data].concat(),
                lines,
                program_length: file.data.len(),
                program: file.data,
                autorun: None,
            })
        }
        Machine::AcornBbcMicro => {
            let program = format198x_acorn_bbc_micro_bas::tokenise(source)?;
            let program_length = program.bytes.len();
            let file = CassetteFile {
                name: bbc_tape_name(name),
                load_address: BBC_LOAD,
                execution_address: BBC_EXECUTION,
                locked: false,
                data: program.bytes.clone(),
            };
            let mut tape = Uef::new(10, 0);
            tape.chunks = file
                .to_chunks()
                .map_err(|e| Error::argument(e.to_string()))?;
            Ok(Built {
                bytes: tape.encode().map_err(|e| Error::build(e.to_string()))?,
                lines,
                program: program.bytes,
                program_length,
                // The player types CHAIN "": a BBC tape cannot start itself.
                autorun: None,
            })
        }
        Machine::AmstradCpc(basic) => {
            let program = format198x_amstrad_cpc_bas::tokenise(basic, source)?.bytes;
            let records = cpc_records(name, cpc_tape::FileType::BASIC, CPC_LOAD, program.clone())?;
            Ok(Built {
                bytes: amstrad_cpc::cdt(&records, cpc_tape::Speed::Baud1000)?,
                lines,
                program_length: program.len(),
                program,
                // The player types RUN": a CPC tape cannot start itself.
                autorun: None,
            })
        }
        Machine::MicrosoftMsx1 => build_msx(source, name, false, microsoft_msx1::Image::Cas),
    }
}

/// Package an MSX listing as a tape: the stored program `CSAVE` writes, which
/// `CLOAD` loads, or with `ascii` the text `SAVE"CAS:"` writes, which
/// `RUN"CAS:"` loads and starts. [`Built::program`] is the stored program
/// either way.
///
/// # Errors
/// Returns the tokeniser's error, which names the source line when there is
/// one.
pub fn build_msx(
    source: &str,
    name: &str,
    ascii: bool,
    image: microsoft_msx1::Image,
) -> Result<Built, Error> {
    let lines = source.lines().filter(|l| !l.trim().is_empty()).count();
    let program = format198x_microsoft_msx_bas::tokenise(source)?.bytes;
    if lines == 0 {
        return Err(Error::input(0, "Enter at least one numbered BASIC line"));
    }
    let contents = if ascii {
        Contents::Text(msx_text(source)?)
    } else {
        Contents::Program(program.clone())
    };
    Ok(Built {
        bytes: microsoft_msx1::tape(vec![(&microsoft_msx1::tape_name(name), contents)], image)?,
        lines,
        program_length: program.len(),
        program,
        autorun: None,
    })
}

/// An MSX listing as `SAVE"CAS:"` writes it, without its end mark.
pub(crate) fn msx_text(source: &str) -> Result<Vec<u8>, Error> {
    use format198x_microsoft_msx_bas::{lex_line, listed_form};
    let mut text = Vec::new();
    for (index, listed) in listed_form(source)? {
        for c in listed.trim_end().chars() {
            if c.is_ascii() {
                text.push(c as u8);
                continue;
            }
            // A remark keeps its characters as they are, after its token.
            let remark =
                lex_line(&format!("1 REM{c}")).map_err(|e| Error::input(index + 1, e.message))?;
            text.extend((remark.pieces.into_iter()).flat_map(|p| p.bytes).skip(1));
        }
        text.extend(b"\r\n");
    }
    Ok(text)
}

/// Package a CPC listing as plain text, the file `SAVE"name",A` writes: each
/// line as `LIST` shows it, ending in a carriage return and a line feed.
/// `RUN"` loads it as it does a stored program, but the machine reads and
/// stores each line as if it were typed. [`Built::program`] is still the
/// stored program.
///
/// # Errors
/// Returns the tokeniser's error, which names the source line when there is
/// one.
pub fn build_ascii(basic: CpcBasic, source: &str, name: &str) -> Result<Built, Error> {
    let lines = source.lines().filter(|l| !l.trim().is_empty()).count();
    let program = format198x_amstrad_cpc_bas::tokenise(basic, source)?.bytes;
    let text = cpc_text(basic, source)?;
    let mut records = cpc_records(name, cpc_tape::FileType::ASCII, 0, text)?;
    // The firmware writes text as it arrives, a buffer at a time, so its
    // headers give the buffer's address and no total.
    for record in &mut records {
        if record.kind == cpc_tape::RecordKind::Header {
            let mut header =
                cpc_tape::Header::from_record(record).map_err(|e| Error::build(e.to_string()))?;
            header.location = CPC_TEXT_BUFFER;
            header.total_length = 0;
            *record = header.to_record();
        }
    }
    Ok(Built {
        bytes: amstrad_cpc::cdt(&records, cpc_tape::Speed::Baud1000)?,
        lines,
        program_length: program.len(),
        program,
        autorun: None,
    })
}

/// A CPC listing as `SAVE"name",A` writes it, without an end marker.
pub(crate) fn cpc_text(basic: CpcBasic, source: &str) -> Result<Vec<u8>, Error> {
    let mut text = Vec::new();
    for (index, listed) in format198x_amstrad_cpc_bas::listed_form(basic, source)? {
        for c in listed.trim_end().chars() {
            text.push(match c {
                // The one character a listing can hold that isn't ASCII.
                '\u{a3}' => 0xA3,
                c => u8::try_from(c)
                    .ok()
                    .filter(u8::is_ascii)
                    .ok_or_else(|| Error::input(index + 1, format!("the CPC has no `{c}`")))?,
            });
        }
        text.extend(b"\r\n");
    }
    Ok(text)
}

fn cpc_records(
    name: &str,
    file_type: cpc_tape::FileType,
    load_address: u16,
    data: Vec<u8>,
) -> Result<Vec<cpc_tape::Record>, Error> {
    cpc_tape::CassetteFile {
        name: cpc_tape_name(name).into_bytes(),
        file_type,
        load_address,
        entry_address: 0,
        data,
    }
    .to_records()
    .map_err(|e| Error::build(e.to_string()))
}

/// A name the Spectrum's ten-byte tape header can hold and the ROM prints as
/// written: its first ten characters, each outside printable ASCII
/// (`0x20..=0x7E`) replaced by `?`. The ROM prints header bytes from its own
/// character set, where bytes from `0x80` are block graphics, UDGs and
/// keywords and bytes below `0x20` are control codes, so a UTF-8 byte would
/// show as neither the character nor a clean truncation.
#[must_use]
pub fn tape_name(name: &str) -> String {
    name.chars()
        .take(10)
        .map(|c| if (' '..='~').contains(&c) { c } else { '?' })
        .collect()
}

/// Build a C64 listing as a tape instead of a `.prg`: the file `SAVE"NAME"`
/// would write, which SHIFT and RUN/STOP load and start. `name` goes through
/// [`commodore_c64::tape_name`].
///
/// # Errors
/// As [`build`], and refuses a program too long for BASIC's memory.
pub fn build_c64_tape(source: &str, name: &str) -> Result<Built, Error> {
    let prg = build(Machine::CommodoreC64, source, name, false)?;
    let name = commodore_c64::tape_name(name);
    let tape = commodore_c64::build(&Program::Basic(source), &name)?;
    Ok(Built {
        bytes: tape.bytes,
        ..prg
    })
}

/// Build a VIC-20 listing as a tape, as [`build_c64_tape`] does.
///
/// # Errors
/// As [`build`].
pub fn build_vic_20_tape(source: &str, memory: Memory, name: &str) -> Result<Built, Error> {
    let prg = build(Machine::CommodoreVic20(memory), source, name, false)?;
    let name = commodore_c64::tape_name(name);
    let tape = commodore_vic_20::build(&Program::Basic(source), memory, &name)?;
    Ok(Built {
        bytes: tape.bytes,
        ..prg
    })
}

/// A name the BBC Micro can load by: [`tape_name`]'s characters, with `_` for
/// each space, `"` and `|`. MOS 1.20 reads the name in `CHAIN "MY GAME"`
/// only as far as the space, so it never finds that file; `"` and `|` are
/// special to it too.
#[must_use]
pub fn bbc_tape_name(name: &str) -> String {
    tape_name(name).replace([' ', '"', '|'], "_")
}

/// A name the CPC's sixteen-byte tape header can hold: its first sixteen
/// characters in capitals, each outside printable ASCII replaced by `?`, and
/// `"` by `_`, because it would end the name in `RUN"NAME"`.
#[must_use]
pub fn cpc_tape_name(name: &str) -> String {
    name.chars()
        .take(cpc_tape::NAME_LENGTH)
        .map(|c| match c {
            '"' => '_',
            ' '..='~' => c.to_ascii_uppercase(),
            _ => '?',
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_ids_round_trip() {
        for m in [
            Machine::SinclairZxSpectrum,
            Machine::CommodoreC64,
            Machine::AcornBbcMicro,
            Machine::AmstradCpc(CpcBasic::V1_0),
        ] {
            assert_eq!(Machine::from_id(m.id()), Some(m));
        }
        assert_eq!(Machine::from_id("bbc-micro"), None);
    }

    #[test]
    fn spectrum_autorun_is_the_first_stored_line_not_the_first_written() {
        let built = build(
            Machine::SinclairZxSpectrum,
            "  20 STOP\n  10 GO TO 20\n",
            "t",
            true,
        )
        .expect("builds");
        assert_eq!(built.autorun, Some(10));
        assert_eq!(built.lines, 2);
    }

    #[test]
    fn tape_names_are_ten_printable_ascii_characters() {
        assert_eq!(tape_name("hello"), "hello");
        assert_eq!(tape_name("shadowkeep-unit-01"), "shadowkeep");
        assert_eq!(tape_name("caf\u{e9}"), "caf?");
        assert_eq!(tape_name("\u{65e5}\u{672c}\tx"), "???x");
        assert_eq!(
            tape_name("\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}"),
            "??????????"
        );
    }

    #[test]
    fn bbc_tape_names_are_ones_the_machine_can_find() {
        assert_eq!(bbc_tape_name("my game"), "my_game");
        assert_eq!(bbc_tape_name("a|b\"c"), "a_b_c");
        assert_eq!(bbc_tape_name("fairway-unit-01"), "fairway-un");
    }

    #[test]
    fn a_bbc_program_is_the_file_save_writes() {
        let built = build(
            Machine::AcornBbcMicro,
            "   10 PRINT \"HI\"\n",
            "hello",
            true,
        )
        .expect("builds");
        let tape = Uef::parse(&built.bytes).expect("parses");
        let files = CassetteFile::read_all(&tape.chunks).expect("reads");
        let program = b"\r\x00\x0a\x0b \xf1 \"HI\"\r\xff";
        assert_eq!(
            files,
            [CassetteFile {
                name: "hello".to_owned(),
                load_address: 0xFFFF_0E00,
                execution_address: 0xFFFF_8023,
                locked: false,
                data: program.to_vec(),
            }]
        );
        assert_eq!(built.program_length, program.len());
        assert_eq!(built.autorun, None);
    }

    /// The records of a `.cdt` this module wrote.
    fn cpc_tape_records(cdt: &[u8]) -> Vec<cpc_tape::Record> {
        format198x_tzx::decode(cdt)
            .expect("parses")
            .blocks
            .iter()
            .filter(|b| b.id() == 0x11)
            .map(|b| cpc_tape::Record::decode(&b.payload()[18..]).expect("a record"))
            .collect()
    }

    /// `10 PRINT "HELLO"` and `20 x=1.5:GOTO 10`, typed into a CPC464 and
    /// saved with `SAVE"TOKENS"` and `SAVE"PLAIN",A`. Each header is what the
    /// ROM wrote up to its unused bytes.
    const CPC_LISTING: &str = "10 PRINT \"HELLO\"\n20 x=1.5:GOTO 10\n";

    #[test]
    fn a_cpc_program_is_the_file_save_writes() {
        let machine = Machine::from_id("amstrad-cpc").expect("known");
        let built = build(machine, CPC_LISTING, "tokens", true).expect("builds");
        let records = cpc_tape_records(&built.bytes);
        assert_eq!(records.len(), 2);
        assert_eq!(
            records[0].data[..28],
            *b"TOKENS\0\0\0\0\0\0\0\0\0\0\x01\xff\x00\x26\x00\x70\x01\xff\x26\x00\x00\x00"
        );
        let program = b"\x0e\x00\x0a\x00\xbf \"HELLO\"\0\
            \x16\x00\x14\x00\x0d\x00\x00\xf8\xef\x1f\x00\x00\x00\x40\x81\x01\xa0 \x1e\x0a\x00\0\
            \0\0";
        assert_eq!(built.program, program);
        assert_eq!(records[1].data[..program.len()], *program);
        assert_eq!((built.lines, built.autorun), (2, None));
    }

    #[test]
    fn a_plain_text_cpc_program_is_the_file_save_a_writes() {
        let built = build_ascii(CpcBasic::V1_0, CPC_LISTING, "plain").expect("builds");
        let records = cpc_tape_records(&built.bytes);
        assert_eq!(records.len(), 2);
        assert_eq!(
            records[0].data[..28],
            *b"PLAIN\0\0\0\0\0\0\0\0\0\0\0\x01\xff\x16\x24\x00\x80\xa3\xff\x00\x00\x00\x00"
        );
        let text = b"10 PRINT \"HELLO\"\r\n20 x=1.5:GOTO 10\r\n";
        assert_eq!(records[1].data[..text.len()], *text);
    }

    #[test]
    fn the_cpc_dialect_decides_which_keywords_there_are() {
        let cpc = Machine::from_id("amstrad-cpc").expect("known");
        let stored = |m| build(m, "10 FRAME\n", "t", true).expect("builds").program;
        assert_eq!(cpc.with_dialect("1.0"), Some(cpc));
        let later = cpc.with_dialect("1.1").expect("known");
        assert_eq!(stored(later)[4], 0xe0, "a keyword in BASIC 1.1");
        assert_eq!(stored(cpc)[4], 0x0d, "a variable in BASIC 1.0");
        assert_eq!(cpc.with_dialect("2"), None);
        assert_eq!(Machine::CommodoreC64.with_dialect("1.0"), None);
    }

    #[test]
    fn cpc_tape_names_are_sixteen_characters_in_capitals() {
        assert_eq!(cpc_tape_name("my game"), "MY GAME");
        assert_eq!(cpc_tape_name("a\"b\u{e9}"), "A_B?");
        assert_eq!(cpc_tape_name("shadowkeep-unit-01"), "SHADOWKEEP-UNIT-");
    }

    #[test]
    fn errors_keep_the_source_line() {
        let err = build(Machine::CommodoreC64, "10 PRINT\nX\n", "t", true).expect_err("fails");
        assert_eq!(err.line, 2);
        let err = build(Machine::AcornBbcMicro, "10 CLS\nX\n", "t", true).expect_err("fails");
        assert_eq!(err.line, 2);
        let err = build(Machine::SinclairZxSpectrum, "\n", "t", true).expect_err("fails");
        assert_eq!(err.line, 0);
    }
}
