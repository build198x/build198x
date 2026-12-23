//! Master an Amstrad CPC program tape (`build198x tape --machine
//! amstrad-cpc`): one machine-code file, in the cassette format the CPC's own
//! firmware writes, so `RUN"` loads and starts it on an unmodified machine.
//!
//! The cassette layout belongs to `format198x-amstrad-cpc-cassette` and the
//! TZX/CDT container to `format198x-tzx`. This module joins them, and checks
//! that the program fits where the firmware can load it.

use crate::basic::Error;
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
}

/// Compose the tape.
///
/// # Errors
/// Refuses an empty program, one outside the RAM the firmware frees for it, an
/// entry outside the program, and a name the header can't hold.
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
    let layout = |e| Error::build(format!("{e}"));
    let records = CassetteFile {
        name: name.clone().into_bytes(),
        file_type: FileType::BINARY,
        load_address: options.load_address,
        entry_address: entry,
        data: options.code.to_vec(),
    }
    .to_records()
    .map_err(layout)?;
    let blocks = u8::try_from(records.len() / 2)
        .map_err(|_| Error::build(format!("{length} bytes of CODE is too long for a tape")))?;

    Ok(Built {
        bytes: cdt(&records, options.speed)?,
        name,
        entry,
        blocks,
    })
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
        }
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
