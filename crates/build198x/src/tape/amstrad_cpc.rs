//! Master an Amstrad CPC program tape (`build198x tape --machine
//! amstrad-cpc`), in the cassette format the CPC's own firmware writes, so
//! `RUN"` loads and starts it on an unmodified machine.
//!
//! Without a loading screen it is one machine-code file. With one it is three
//! files: a BASIC loader, then the screen and the program.
//!
//! The cassette layout belongs to `format198x-amstrad-cpc-cassette` and the
//! TZX/CDT container to `format198x-tzx`. This module joins them, and checks
//! that the program fits where the firmware can load it.

use crate::basic::{CPC_LOAD, CpcBasic, Error, Machine, lint};
use format198x_amstrad_cpc_bas as bas;
use format198x_amstrad_cpc_cassette::{
    BLOCK_GAP_MS, CassetteFile, FileType, LEADER_ONES, RECORD_GAP_MS, Record, RecordKind,
};
pub use format198x_amstrad_cpc_cassette::{NAME_LENGTH, Speed};
use format198x_tzx::{Block, Tzx, Version, encode};

/// The lowest address a program can load at: `MC BOOT PROGRAM` frees RAM from
/// here up (*CPC464 Firmware*, section 12.3).
pub const RAM_START: u32 = 0x0040;

/// One past the last address a program can load at: the firmware's own
/// variables start here (*CPC464 Firmware*, section 12.3).
pub const RAM_END: u32 = 0xb100;

/// Where the screen's memory starts.
pub const SCREEN_START: u16 = 0xc000;

/// The bytes a screen's memory holds, and how many there are up to the last
/// one it shows. The 48 after that are spare.
pub const SCREEN_LENGTHS: [usize; 2] = [0x4000, 0x3fd0];

/// The names the loader looks for.
pub(crate) const SCREEN_NAME: &str = "SCREEN";
pub(crate) const CODE_NAME: &str = "CODE";

/// How many inks a screen mode has: 16, 4 or 2 in modes 0 to 2.
#[must_use]
pub const fn inks(mode: u8) -> Option<usize> {
    match mode {
        0 => Some(16),
        1 => Some(4),
        2 => Some(2),
        _ => None,
    }
}

/// A picture to show while the program loads.
#[derive(Debug, Clone, Copy)]
pub struct Screen<'a> {
    /// Screen memory from [`SCREEN_START`], one of [`SCREEN_LENGTHS`].
    pub data: &'a [u8],
    /// The mode it is for, 0 to 2.
    pub mode: u8,
    /// BASIC's colour number, 0 to 26, for each of the mode's inks; empty to
    /// keep the machine's own.
    pub palette: &'a [u8],
    /// The border's colour, 0 to 26; `None` to keep the machine's own.
    pub border: Option<u8>,
}

/// The speed the CLI names: `1000` or `2000`.
#[must_use]
pub fn speed_from_id(id: &str) -> Option<Speed> {
    match id {
        "1000" => Some(Speed::Baud1000),
        "2000" => Some(Speed::Baud2000),
        _ => None,
    }
}

/// What to put on the tape.
#[derive(Debug, Clone, Copy)]
pub struct Options<'a> {
    /// The assembled program.
    pub code: &'a [u8],
    /// Where it loads.
    pub load_address: u16,
    /// Where it starts; `None` for the load address.
    pub entry: Option<u16>,
    /// Its name on the tape, up to 16 characters.
    pub name: &'a str,
    /// Recording speed.
    pub speed: Speed,
    /// A loading screen, if it has one.
    pub screen: Option<Screen<'a>>,
}

/// A mastered tape and what went onto it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// The `.cdt` bytes.
    pub bytes: Vec<u8>,
    /// The name in the headers.
    pub name: String,
    /// Where the program starts.
    pub entry: u16,
    /// How many blocks of up to 2 KB the program fills.
    pub blocks: u8,
    /// The BASIC listing that leads a tape with a loading screen.
    pub loader_source: Option<String>,
}

/// Compose the tape.
///
/// # Errors
/// Refuses an empty program, one outside the RAM the firmware frees for it, an
/// entry outside the program, a name the header can't hold, and a screen or
/// palette that doesn't fit its mode.
pub fn build(options: &Options<'_>) -> Result<Built, Error> {
    let length = options.code.len();
    if length == 0 {
        return Err(Error::input(0, "the CODE is empty"));
    }
    let load = u32::from(options.load_address);
    let end = load.saturating_add(u32::try_from(length).unwrap_or(u32::MAX));
    if load < RAM_START || end > RAM_END {
        return Err(Error::build(format!(
            "{length} bytes of CODE at {load} end at {}; a CPC program loaded from tape must lie within {RAM_START}–{}",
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
    let name = tape_name(options.name)?;
    let file = |name: &str, file_type, load_address, entry_address, data: &[u8]| {
        CassetteFile {
            name: name.as_bytes().to_vec(),
            file_type,
            load_address,
            entry_address,
            data: data.to_vec(),
        }
        .to_records()
        .map_err(|e| Error::build(e.to_string()))
    };
    let program = |name| {
        let (load, code) = (options.load_address, options.code);
        file(name, FileType::BINARY, load, entry, code)
    };
    let (mut records, code, loader_source) = match options.screen {
        None => (Vec::new(), program(&name)?, None),
        Some(screen) => {
            check_screen(&screen)?;
            let source = loader(&screen);
            let basic = CpcBasic::V1_0;
            if let Some(first) = lint::check(Machine::AmstradCpc(basic), &source)?.first() {
                return Err(Error::build(format!("the loader: {}", first.message)));
            }
            let stored = bas::tokenise(basic, &source)?.bytes;
            let mut records = file(&name, FileType::BASIC, CPC_LOAD, 0, &stored)?;
            let at = SCREEN_START;
            records.extend(file(SCREEN_NAME, FileType::BINARY, at, at, screen.data)?);
            (records, program(CODE_NAME)?, Some(source))
        }
    };
    let blocks = u8::try_from(code.len() / 2)
        .map_err(|_| Error::build(format!("{length} bytes of CODE is too long for a tape")))?;
    records.extend(code);

    Ok(Built {
        bytes: cdt(&records, options.speed)?,
        name,
        entry,
        blocks,
        loader_source,
    })
}

pub(crate) fn check_screen(screen: &Screen<'_>) -> Result<(), Error> {
    let Some(inks) = inks(screen.mode) else {
        return Err(Error::argument(format!("MODE {} is not 0–2", screen.mode)));
    };
    if !SCREEN_LENGTHS.contains(&screen.data.len()) {
        let [all, shown] = SCREEN_LENGTHS;
        return Err(Error::input(
            0,
            format!(
                "a CPC screen is {all} bytes, or the {shown} up to the last it shows; this one is {}",
                screen.data.len()
            ),
        ));
    }
    if !screen.palette.is_empty() && screen.palette.len() != inks {
        return Err(Error::argument(format!(
            "MODE {} has {inks} inks; the palette gives {}",
            screen.mode,
            screen.palette.len()
        )));
    }
    if let Some(colour) = (screen.palette.iter().chain(&screen.border)).find(|c| **c > 26) {
        return Err(Error::argument(format!("colour {colour} is not 0–26")));
    }
    Ok(())
}

/// The BASIC program that shows the screen and starts the program. A `!`
/// before a name stops the firmware printing its messages over the picture.
/// `RUN` closes BASIC down before it loads machine code, so the program may
/// load over this one.
pub(crate) fn loader(screen: &Screen<'_>) -> String {
    let mut lines = vec![format!("MODE {}", screen.mode)];
    lines.extend(screen.border.map(|colour| format!("BORDER {colour}")));
    lines.extend(
        (screen.palette.iter().enumerate()).map(|(ink, colour)| format!("INK {ink},{colour}")),
    );
    lines.push(format!("LOAD \"!{SCREEN_NAME}\",&{SCREEN_START:X}"));
    lines.push(format!("RUN \"!{CODE_NAME}\""));
    (lines.iter().zip(1..))
        .map(|(line, n)| format!("{} {line}\n", n * 10))
        .collect()
}

/// The name as the header holds it, in capitals. The CPC464 ROM ignores case
/// when it looks for a name.
fn tape_name(name: &str) -> Result<String, Error> {
    if name.len() > NAME_LENGTH
        || !name
            .bytes()
            .all(|b| (b' '..=b'~').contains(&b) && b != b'"')
    {
        return Err(Error::argument(format!(
            "tape name `{name}` must be up to {NAME_LENGTH} plain ASCII characters, without quotes"
        )));
    }
    Ok(name.to_ascii_uppercase())
}

/// A `.cdt` of these records, after a short silence.
pub(crate) fn cdt(records: &[Record], speed: Speed) -> Result<Vec<u8>, Error> {
    let mut tape = vec![block(0x20, BLOCK_GAP_MS.to_le_bytes().to_vec())?];
    for record in records {
        tape.push(turbo_block(record, speed)?);
    }
    Ok(encode(&Tzx::new(Version::new(1, 20), tape)))
}

/// One record as a TZX turbo-speed block, with the gap that follows it.
fn turbo_block(record: &Record, speed: Speed) -> Result<Block, Error> {
    let bytes = record.encode();
    let pause_ms = match record.kind {
        RecordKind::Header => RECORD_GAP_MS,
        RecordKind::Data => BLOCK_GAP_MS,
    };
    let zero = half_zero_pulse(speed);
    let one = zero * 2;
    let mut payload = Vec::with_capacity(18 + bytes.len());
    // The leader is one bits, two pulses each, then a single zero bit where
    // TZX has its syncs.
    for field in [one, zero, zero, zero, one, LEADER_ONES * 2] {
        payload.extend(field.to_le_bytes());
    }
    payload.push(8); // bits used in the last byte
    payload.extend(pause_ms.to_le_bytes());
    let length = u32::try_from(bytes.len()).unwrap_or(u32::MAX).to_le_bytes();
    payload.extend(&length[..3]);
    payload.extend(bytes);
    block(0x11, payload)
}

/// Half a zero bit in TZX's 3.5 MHz clock periods, to the nearest one.
fn half_zero_pulse(speed: Speed) -> u16 {
    let periods = (speed.half_zero_ns() * 7 + 1000) / 2000;
    u16::try_from(periods).unwrap_or(u16::MAX)
}

fn block(id: u8, payload: Vec<u8>) -> Result<Block, Error> {
    Block::new(id, payload).map_err(|e| Error::build(format!("tape block {id:#04x}: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use format198x_tzx::decode;

    fn options(code: &[u8]) -> Options<'_> {
        Options {
            code,
            load_address: 0x4000,
            entry: None,
            name: "game",
            speed: Speed::Baud1000,
            screen: None,
        }
    }

    fn files(cdt: &[u8]) -> Vec<CassetteFile> {
        let records: Vec<Record> = (decode(cdt).unwrap().blocks.iter())
            .filter(|b| b.id() == 0x11)
            .map(|b| Record::decode(&b.payload()[18..]).unwrap())
            .collect();
        CassetteFile::read_all(&records).unwrap()
    }

    #[test]
    fn a_loading_screen_goes_between_a_loader_and_the_program() {
        let picture = vec![0x5a; 0x4000];
        let mut o = options(&[0xc9]);
        o.speed = Speed::Baud2000;
        o.screen = Some(Screen {
            data: &picture,
            mode: 1,
            palette: &[0, 26, 6, 24],
            border: Some(0),
        });
        let built = build(&o).unwrap();
        let source = "10 MODE 1\n20 BORDER 0\n30 INK 0,0\n40 INK 1,26\n50 INK 2,6\n60 INK 3,24\n\
                      70 LOAD \"!SCREEN\",&C000\n80 RUN \"!CODE\"\n";
        assert_eq!(built.loader_source.as_deref(), Some(source));
        assert_eq!(built.blocks, 1, "the program's own");
        let files = files(&built.bytes);
        let summary: Vec<_> = (files.iter())
            .map(|f| (f.name.as_slice(), f.file_type, f.load_address))
            .collect();
        assert_eq!(
            summary,
            [
                (&b"GAME"[..], FileType::BASIC, 0x0170),
                (b"SCREEN", FileType::BINARY, 0xc000),
                (b"CODE", FileType::BINARY, 0x4000),
            ]
        );
        assert_eq!(files[1].data, picture);
        assert_eq!(files[2].data, [0xc9]);
    }

    #[test]
    fn a_loading_screen_must_fit_its_mode() {
        let refusal = |length, mode, palette: &[u8], border| {
            let picture = vec![0; length];
            let mut o = options(&[0xc9]);
            o.screen = Some(Screen {
                data: &picture,
                mode,
                palette,
                border,
            });
            build(&o).err().map(|e| e.message).unwrap_or_default()
        };
        assert_eq!(refusal(0x4000, 0, &[], None), "");
        assert_eq!(refusal(0x3fd0, 2, &[0, 26], Some(26)), "");
        assert!(refusal(0x4000, 3, &[], None).contains("MODE 3"));
        assert!(refusal(16000, 1, &[], None).contains("this one is 16000"));
        assert!(refusal(0x4000, 1, &[0, 1], None).contains("has 4 inks"));
        assert!(refusal(0x4000, 2, &[0, 27], None).contains("colour 27"));
        assert!(refusal(0x4000, 2, &[], Some(27)).contains("colour 27"));
    }

    #[test]
    fn the_tape_holds_the_file_the_cassette_crate_reads_back() {
        let code: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        let mut o = options(&code);
        o.entry = Some(0x4003);
        let built = build(&o).unwrap();
        assert_eq!((built.blocks, built.name.as_str()), (3, "GAME"));
        let tape = decode(&built.bytes).unwrap();
        let records: Vec<Record> = tape
            .blocks
            .iter()
            .filter(|b| b.id() == 0x11)
            .map(|b| Record::decode(&b.payload()[18..]).unwrap())
            .collect();
        let file = CassetteFile {
            name: b"GAME".to_vec(),
            file_type: FileType::BINARY,
            load_address: 0x4000,
            entry_address: 0x4003,
            data: code,
        };
        assert_eq!(CassetteFile::read_all(&records), Ok(vec![file]));
    }

    #[test]
    fn ones_last_twice_as_long_as_zeros_at_both_speeds() {
        for (speed, zero) in [(Speed::Baud1000, 1167u16), (Speed::Baud2000, 583)] {
            let mut o = options(&[0xc9]);
            o.speed = speed;
            let tape = decode(&build(&o).unwrap().bytes).unwrap();
            let fields: Vec<u16> = tape.blocks[1].payload()[..12]
                .chunks(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect();
            assert_eq!(fields, [zero * 2, zero, zero, zero, zero * 2, 4096]);
        }
    }

    #[test]
    fn a_program_must_fit_the_ram_the_firmware_frees() {
        let all = vec![0; 0xb0c0];
        let mut o = options(&all);
        o.load_address = 0x40;
        assert_eq!(build(&o).unwrap().blocks, 23, "&0040 to &B0FF fits exactly");
        o.load_address = 0x41;
        assert!(build(&o).unwrap_err().message.contains("64–45311"));
        let mut o = options(&[0xc9]);
        o.load_address = 0x3f;
        assert!(build(&o).is_err());
        o.load_address = 0xffff;
        assert!(build(&o).is_err());
        assert!(build(&options(&[])).unwrap_err().message.contains("empty"));
    }

    #[test]
    fn the_entry_must_be_inside_the_code() {
        for (entry, ok) in [
            (0x3fff, false),
            (0x4000, true),
            (0x4001, true),
            (0x4002, false),
        ] {
            let mut o = options(&[0, 0xc9]);
            o.entry = Some(entry);
            assert_eq!(build(&o).is_ok(), ok, "{entry:#x}");
        }
    }

    #[test]
    fn a_name_must_be_one_the_firmware_can_look_for() {
        let mut o = options(&[0xc9]);
        for (name, ok) in [
            ("", true),
            ("sixteen letters!", true),
            ("seventeen letters", false),
            ("caf\u{e9}", false),
            ("a\"b", false),
        ] {
            o.name = name;
            assert_eq!(build(&o).is_ok(), ok, "{name}");
        }
    }
}
