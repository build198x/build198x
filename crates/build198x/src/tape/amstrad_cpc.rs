//! Master an Amstrad CPC program tape (`build198x tape --machine
//! amstrad-cpc`): one machine-code file, in the cassette format the CPC's own
//! firmware writes, so `RUN"` loads and starts it on an unmodified machine.
//!
//! The record layout is from Amstrad's *CPC464 Firmware* manual (1984),
//! sections 8.1 to 8.4. The gaps and the trailer length, which the held copy
//! doesn't show legibly, were measured from a tape the CPC464 ROM saved in
//! MAME. The TZX/CDT container belongs to `format198x-tzx`.

use crate::basic::Error;
use format198x_tzx::{Block, Tzx, Version, encode};

/// The lowest address a program can load at: `MC BOOT PROGRAM` frees RAM from
/// here up (*CPC464 Firmware*, section 12.3).
pub const RAM_START: u32 = 0x0040;

/// One past the last address a program can load at: the firmware's own
/// variables start here (*CPC464 Firmware*, section 12.3).
pub const RAM_END: u32 = 0xb100;

/// Longest name a tape header holds.
pub const NAME_LENGTH: usize = 16;

/// Most data one block carries.
const BLOCK_LENGTH: usize = 2048;
/// Bytes a CRC covers; short segments are padded with zeros.
const SEGMENT_LENGTH: usize = 256;
/// Marks a header record, so the firmware can't mistake data for one.
const HEADER_SYNC: u8 = 0x2c;
/// Marks a data record.
const DATA_SYNC: u8 = 0x16;
/// File type for an unprotected machine-code file.
const BINARY: u8 = 0x02;
/// The leader's 2048 one bits, two pulses each.
const LEADER_PULSES: u16 = 4096;
/// The trailer's 32 one bits.
const TRAILER: [u8; 4] = [0xff; 4];
/// Gap between a block's header and its data, measured from the ROM.
const RECORD_GAP_MS: u16 = 15;
/// Gap around blocks, measured from the ROM: time for the motor to stop,
/// start and settle.
const BLOCK_GAP_MS: u16 = 2670;

/// How fast the tape plays. The firmware times each leader, so it reads
/// either without being told.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Speed {
    /// 1000 baud, the firmware's default (`SPEED WRITE 0`).
    #[default]
    Baud1000,
    /// 2000 baud (`SPEED WRITE 1`): half the wait, less margin on worn tape.
    Baud2000,
}

impl Speed {
    /// The speed the CLI names: `1000` or `2000`.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "1000" => Some(Self::Baud1000),
            "2000" => Some(Self::Baud2000),
            _ => None,
        }
    }

    /// Average bits a second.
    #[must_use]
    pub fn baud(self) -> u16 {
        match self {
            Self::Baud1000 => 1000,
            Self::Baud2000 => 2000,
        }
    }

    /// Half a zero bit, in TZX's 3.5 MHz clock periods. A one is twice as
    /// long, so a zero's half is a third of the average bit.
    fn zero_pulse(self) -> u16 {
        match self {
            Self::Baud1000 => 1167,
            Self::Baud2000 => 583,
        }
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
    let too_long = |_| Error::build(format!("{length} bytes of CODE is too long for a tape"));
    let total = u16::try_from(length).map_err(too_long)?;
    let blocks = u8::try_from(length.div_ceil(BLOCK_LENGTH)).map_err(too_long)?;

    let mut tape = vec![block(0x20, BLOCK_GAP_MS.to_le_bytes().to_vec())?];
    let mut location = options.load_address;
    for (number, data) in (1..=blocks).zip(options.code.chunks(BLOCK_LENGTH)) {
        let data_length = u16::try_from(data.len()).map_err(too_long)?;
        let mut header = [0u8; 28];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[16] = number;
        header[17] = if number == blocks { 0xff } else { 0 };
        header[18] = BINARY;
        header[19..21].copy_from_slice(&data_length.to_le_bytes());
        header[21..23].copy_from_slice(&location.to_le_bytes());
        header[23] = if number == 1 { 0xff } else { 0 };
        header[24..26].copy_from_slice(&total.to_le_bytes());
        header[26..28].copy_from_slice(&entry.to_le_bytes());
        tape.push(record(HEADER_SYNC, &header, options.speed, RECORD_GAP_MS)?);
        tape.push(record(DATA_SYNC, data, options.speed, BLOCK_GAP_MS)?);
        location = location.wrapping_add(data_length);
    }

    Ok(Built {
        bytes: encode(&Tzx::new(Version::new(1, 20), tape)),
        name,
        entry,
        blocks,
    })
}

/// The name as the header holds it. `RUN"name` looks for capitals, so a name
/// in lower case could never be asked for.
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

/// One record: leader, sync byte, segments with their CRCs, and trailer.
fn record(sync: u8, data: &[u8], speed: Speed, pause_ms: u16) -> Result<Block, Error> {
    let mut bytes = vec![sync];
    for chunk in data.chunks(SEGMENT_LENGTH) {
        let mut segment = [0u8; SEGMENT_LENGTH];
        segment[..chunk.len()].copy_from_slice(chunk);
        bytes.extend(segment);
        bytes.extend((!crc(&segment)).to_be_bytes());
    }
    bytes.extend(TRAILER);

    let zero = speed.zero_pulse();
    let one = zero * 2;
    let mut payload = Vec::with_capacity(18 + bytes.len());
    // The leader is one bits, then a single zero bit where TZX has its syncs.
    for field in [one, zero, zero, zero, one, LEADER_PULSES] {
        payload.extend(field.to_le_bytes());
    }
    payload.push(8); // bits used in the last byte
    payload.extend(pause_ms.to_le_bytes());
    let length = u32::try_from(bytes.len()).unwrap_or(u32::MAX).to_le_bytes();
    payload.extend(&length[..3]);
    payload.extend(bytes);
    block(0x11, payload)
}

fn block(id: u8, payload: Vec<u8>) -> Result<Block, Error> {
    Block::new(id, payload).map_err(|e| Error::build(format!("tape block {id:#04x}: {e}")))
}

/// CRC-16 with polynomial X^16 + X^12 + X^5 + 1 and a seed of `$FFFF`
/// (*CPC464 Firmware*, section 8.2). The tape holds its complement.
fn crc(data: &[u8]) -> u16 {
    data.iter().fold(0xffff, |crc, &byte| {
        (0..8).fold(crc ^ (u16::from(byte) << 8), |crc, _| {
            if crc & 0x8000 == 0 {
                crc << 1
            } else {
                (crc << 1) ^ 0x1021
            }
        })
    })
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

    /// A record's bytes after the 18-byte turbo-block fields.
    fn records(tape: &[u8]) -> Vec<Vec<u8>> {
        let tape = decode(tape).unwrap();
        tape.blocks
            .iter()
            .filter(|b| b.id() == 0x11)
            .map(|b| b.payload()[18..].to_vec())
            .collect()
    }

    /// Header bytes and CRCs from a tape the CPC464 ROM wrote in MAME for
    /// `SAVE"ORACLE",B,&4000,2500,&4003`, with &4000 up holding zeros.
    #[test]
    fn records_match_the_ones_the_cpc464_rom_saves() {
        let code = [0u8; 2500];
        let mut o = options(&code);
        o.name = "oracle";
        o.entry = Some(0x4003);
        let built = build(&o).unwrap();
        assert_eq!((built.blocks, built.name.as_str()), (2, "ORACLE"));
        let records = records(&built.bytes);
        assert_eq!(records.len(), 4);

        let rom_headers: [([u8; 12], [u8; 2]); 2] = [
            (
                [1, 0, 2, 0, 8, 0, 0x40, 0xff, 0xc4, 9, 3, 0x40],
                [0x51, 0x90],
            ),
            (
                [2, 0xff, 2, 0xc4, 1, 0, 0x48, 0, 0xc4, 9, 3, 0x40],
                [0xac, 0xcb],
            ),
        ];
        for (record, (fields, crc)) in [&records[0], &records[2]].into_iter().zip(rom_headers) {
            assert_eq!(record.len(), 1 + 258 + 4);
            assert_eq!(record[0], 0x2c);
            assert_eq!(&record[1..17], b"ORACLE\0\0\0\0\0\0\0\0\0\0");
            assert_eq!(record[17..29], fields);
            assert!(record[29..257].iter().all(|&b| b == 0));
            assert_eq!(record[257..259], crc);
            assert_eq!(record[259..], [0xff; 4]);
        }
        for (record, segments) in [(&records[1], 8), (&records[3], 2)] {
            assert_eq!(record.len(), 1 + segments * 258 + 4);
            assert_eq!(record[0], 0x16);
            assert_eq!(record[257..259], [0xbe, 0x17]);
        }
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
