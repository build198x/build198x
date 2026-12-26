//! Master an MSX tape (`build198x tape --machine microsoft-msx1`) of one
//! machine-code file, which `BLOAD"CAS:",R` loads and starts.
//!
//! The layout belongs to `format198x-microsoft-msx-cassette`. This module
//! checks that the program fits where BASIC can load it, and turns a tape into
//! sound for a real machine.

use crate::basic::Error;
use format198x_microsoft_msx_cassette::{CassetteFile, Contents, GAP_MS, Record, write_cas};
pub use format198x_microsoft_msx_cassette::{NAME_LENGTH, Speed};

/// The lowest address a program can load at: the start of the RAM that BASIC
/// has in view on a machine with 32 KB or more. With 16 KB it starts at 49152.
pub const RAM_START: u32 = 0x8000;

/// One past the last address a program can load at. BASIC's stack reaches down
/// to `$F062` while it loads (measured on three machines).
pub const RAM_END: u32 = 0xf000;

/// Samples a second in a [`Image::Wav`]. Every wave is a whole number of them.
pub const SAMPLE_RATE: u32 = 48_000;

/// How a tape is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Image {
    /// A `.cas` image, for emulators. It has no speed.
    Cas,
    /// Sound at this speed, to record or to play into a real machine.
    Wav(Speed),
}

/// The speed the CLI names: `1200` or `2400`.
#[must_use]
pub fn speed_from_id(id: &str) -> Option<Speed> {
    match id {
        "1200" => Some(Speed::Baud1200),
        "2400" => Some(Speed::Baud2400),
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
    /// Its name on the tape, up to [`NAME_LENGTH`] characters.
    pub name: &'a str,
    /// How to store the tape.
    pub image: Image,
}

/// A mastered tape and what went onto it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// The image's bytes.
    pub bytes: Vec<u8>,
    /// Where the program starts.
    pub entry: u16,
}

/// Compose the tape.
///
/// # Errors
/// Refuses an empty program, one outside the RAM BASIC leaves for it, an entry
/// outside the program, and a name the tape can't hold.
pub fn build(options: &Options<'_>) -> Result<Built, Error> {
    let length = options.code.len();
    if length == 0 {
        return Err(Error::input(0, "the CODE is empty"));
    }
    let load = u32::from(options.load_address);
    let end = load.saturating_add(u32::try_from(length).unwrap_or(u32::MAX));
    if load < RAM_START || end > RAM_END {
        return Err(Error::build(format!(
            "{length} bytes of CODE at {load} end at {}; an MSX program loaded from tape must lie within {RAM_START}–{}",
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
    if options.name.len() > NAME_LENGTH || options.name != tape_name(options.name) {
        return Err(Error::argument(format!(
            "tape name `{}` must be up to {NAME_LENGTH} plain ASCII characters, without quotes",
            options.name
        )));
    }
    let contents = Contents::Binary {
        load_address: options.load_address,
        entry_address: entry,
        data: options.code.to_vec(),
    };
    Ok(Built {
        bytes: tape(options.name, contents, options.image)?,
        entry,
    })
}

/// A name the tape can hold: its first six characters, with any that BASIC
/// can't ask for as `-`.
#[must_use]
pub fn tape_name(name: &str) -> String {
    name.chars()
        .take(NAME_LENGTH)
        .map(|c| match c {
            '"' => '-',
            ' '..='~' => c,
            _ => '-',
        })
        .collect()
}

/// A tape of one file.
pub(crate) fn tape(name: &str, contents: Contents, image: Image) -> Result<Vec<u8>, Error> {
    let file = CassetteFile {
        name: name.as_bytes().to_vec(),
        contents,
    };
    let records = file.to_records().map_err(|e| Error::build(e.to_string()))?;
    match image {
        Image::Cas => write_cas(&records)
            .map_err(|e| Error::build(format!("{e}; write a .wav instead, which can hold it"))),
        Image::Wav(speed) => wav(&records, speed),
    }
}

/// The records as 8-bit mono sound, with a second of silence at the end.
fn wav(records: &[Record], speed: Speed) -> Result<Vec<u8>, Error> {
    const HIGH: u8 = 208;
    const LOW: u8 = 48;
    const SILENCE: u8 = 128;
    // Half a short wave: a bit is four of them, whichever it is.
    let half = SAMPLE_RATE as usize / (4 * usize::from(speed.baud()));
    let mut sound = Vec::new();
    let wave = |sound: &mut Vec<u8>, half: usize| {
        sound.resize(sound.len() + half, HIGH);
        sound.resize(sound.len() + half, LOW);
    };
    let bit = |sound: &mut Vec<u8>, one: bool| {
        if one {
            wave(sound, half);
            wave(sound, half);
        } else {
            wave(sound, half * 2);
        }
    };
    let gap = SAMPLE_RATE as usize * usize::from(GAP_MS) / 1000;
    for record in records {
        sound.resize(sound.len() + gap, SILENCE);
        for _ in 0..speed.leader_waves(record.leader) {
            wave(&mut sound, half);
        }
        for byte in &record.data {
            bit(&mut sound, false);
            for n in 0..8 {
                bit(&mut sound, byte >> n & 1 == 1);
            }
            bit(&mut sound, true);
            bit(&mut sound, true);
        }
    }
    sound.resize(sound.len() + SAMPLE_RATE as usize, SILENCE);

    let length =
        u32::try_from(sound.len()).map_err(|_| Error::build("the tape is too long for a .wav"))?;
    let mut bytes = Vec::with_capacity(44 + sound.len());
    bytes.extend(b"RIFF");
    bytes.extend((36 + length).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes()); // uncompressed
    bytes.extend(1u16.to_le_bytes()); // mono
    bytes.extend(SAMPLE_RATE.to_le_bytes());
    bytes.extend(SAMPLE_RATE.to_le_bytes()); // bytes a second
    bytes.extend(1u16.to_le_bytes()); // bytes a sample
    bytes.extend(8u16.to_le_bytes()); // bits a sample
    bytes.extend(b"data");
    bytes.extend(length.to_le_bytes());
    bytes.extend(sound);
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use format198x_microsoft_msx_cassette::read_cas;

    fn options(code: &[u8]) -> Options<'_> {
        Options {
            code,
            load_address: 0x9000,
            entry: None,
            name: "GAME",
            image: Image::Cas,
        }
    }

    #[test]
    fn the_tape_holds_the_file_the_cassette_crate_reads_back() {
        let mut o = options(&[0, 0xc9]);
        o.entry = Some(0x9001);
        let built = build(&o).unwrap();
        assert_eq!(built.entry, 0x9001);
        let file = CassetteFile {
            name: b"GAME".to_vec(),
            contents: Contents::Binary {
                load_address: 0x9000,
                entry_address: 0x9001,
                data: vec![0, 0xc9],
            },
        };
        let records = read_cas(&built.bytes).unwrap();
        assert_eq!(CassetteFile::read_all(&records), [Ok(file)]);
    }

    #[test]
    fn a_program_must_fit_the_ram_basic_leaves() {
        let all = vec![0; 0x7000];
        let mut o = options(&all);
        o.load_address = 0x8000;
        assert!(build(&o).is_ok(), "32768 to 61439 fits exactly");
        o.load_address = 0x8001;
        assert!(build(&o).unwrap_err().message.contains("32768–61439"));
        let mut o = options(&[0xc9]);
        o.load_address = 0x7fff;
        assert!(build(&o).is_err());
        assert!(build(&options(&[])).unwrap_err().message.contains("empty"));
    }

    #[test]
    fn the_entry_and_name_are_checked() {
        for (entry, ok) in [(0x8fff, false), (0x9000, true), (0x9001, false)] {
            let mut o = options(&[0xc9]);
            o.entry = Some(entry);
            assert_eq!(build(&o).is_ok(), ok, "{entry}");
        }
        for (name, ok) in [
            ("SIXSIX", true),
            ("SEVENSE", false),
            ("A\"", false),
            ("é", false),
        ] {
            let mut o = options(&[0xc9]);
            o.name = name;
            assert_eq!(build(&o).is_ok(), ok, "{name}");
        }
        assert_eq!(tape_name("my \"café\" game"), "my -ca");
    }

    /// The waves themselves, read back as a machine would hear them.
    #[test]
    fn the_sound_spells_out_the_records() {
        let code: Vec<u8> = (0..=255).collect();
        let mut o = options(&code);
        let records = read_cas(&build(&o).unwrap().bytes).unwrap();
        for (speed, half) in [(Speed::Baud1200, 10), (Speed::Baud2400, 5)] {
            o.image = Image::Wav(speed);
            let wav = build(&o).unwrap().bytes;
            assert_eq!(&wav[..4], b"RIFF");
            assert_eq!(&wav[40..44], (wav.len() as u32 - 44).to_le_bytes());
            let runs: Vec<(u8, usize)> = (wav[44..].chunk_by(|a, b| a == b))
                .map(|run| (run[0], run.len()))
                .collect();
            let tones: Vec<&[(u8, usize)]> = runs
                .split(|r| r.0 == 128)
                .filter(|t| !t.is_empty())
                .collect();
            assert_eq!(tones.len(), 2);
            for (tone, record) in tones.into_iter().zip(&records) {
                let leader = usize::from(speed.leader_waves(record.leader)) * 2;
                assert!(tone[..leader].iter().all(|r| r.1 == half));
                let (mut bits, mut at) = (Vec::new(), leader);
                while at < tone.len() {
                    let one = tone[at].1 == half;
                    let n = if one { 4 } else { 2 };
                    let want = if one { half } else { half * 2 };
                    assert!(tone[at..at + n].iter().all(|r| r.1 == want));
                    bits.push(one);
                    at += n;
                }
                let bytes: Vec<u8> = (bits.chunks(11))
                    .map(|b| {
                        assert_eq!((b[0], b[9], b[10]), (false, true, true));
                        (0..8).map(|n| u8::from(b[n + 1]) << n).sum()
                    })
                    .collect();
                // The image pads each record to a multiple of eight bytes.
                assert!(record.data.starts_with(&bytes));
                assert!(record.data[bytes.len()..].iter().all(|b| *b == 0));
                assert!(record.data.len() - bytes.len() < 8);
            }
        }
    }
}
