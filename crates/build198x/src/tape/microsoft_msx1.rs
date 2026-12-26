//! Master an MSX tape (`build198x tape --machine microsoft-msx1`) of one
//! machine-code file, which `BLOAD"CAS:",R` loads and starts.
//!
//! With a loading screen it is four files, and `RUN"CAS:"` starts it: a BASIC
//! loader, the picture's shapes, its colours, then the program. A half of the
//! picture is small enough to pass through RAM on a 16 KB machine.
//!
//! The layout belongs to `format198x-microsoft-msx-cassette`. This module
//! checks that the program fits where BASIC can load it, and turns a tape into
//! sound for a real machine.

use crate::basic::{Error, msx_text};
use format198x_microsoft_msx_cassette::{CassetteFile, Contents, GAP_MS, Record, write_cas};
pub use format198x_microsoft_msx_cassette::{NAME_LENGTH, Speed};

/// The lowest address a program can load at: the start of the RAM that BASIC
/// has in view on a machine with 32 KB or more. With 16 KB it starts at 49152.
pub const RAM_START: u32 = 0x8000;

/// One past the last address a program can load at. BASIC's stack reaches down
/// to `$F062` while it loads (measured on three machines).
pub const RAM_END: u32 = 0xf000;

/// The bytes a picture's shapes take, and its colours.
pub(crate) const HALF: usize = 0x1800;

/// Where the shapes, the table of which shape goes where, and the colours sit
/// in video RAM in SCREEN 2.
pub(crate) const SHAPES: usize = 0;
pub(crate) const NAMES: usize = 0x1800;
pub(crate) const COLOURS: usize = 0x2000;

/// Video RAM up to the end of the colours, and all of it.
const VRAM_LENGTHS: [usize; 2] = [COLOURS + HALF, 0x4000];

/// Where each half of the picture passes through RAM. It is above the loader
/// on a 16 KB machine, whose BASIC starts at `$C000`, and ends at `$D90B`,
/// below the memory a disc system takes.
const BUFFER: u16 = 0xc100;

/// `LDIRVM`, the BIOS call that copies RAM to video RAM.
const LDIRVM: u16 = 0x005c;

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

/// A SCREEN 2 picture to show while the program loads.
#[derive(Debug, Clone, Copy)]
pub struct Screen<'a> {
    /// The picture: 6,144 bytes of shapes and 6,144 of colours, or video RAM
    /// from its start. Either can have the 7-byte header `BSAVE` writes.
    pub data: &'a [u8],
    /// The border's colour, 0 to 15; `None` to keep the machine's own.
    pub border: Option<u8>,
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
    /// A loading screen, if it has one.
    pub screen: Option<Screen<'a>>,
}

/// A mastered tape and what went onto it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// The image's bytes.
    pub bytes: Vec<u8>,
    /// Where the program starts.
    pub entry: u16,
    /// The BASIC listing that leads a tape with a loading screen.
    pub loader_source: Option<String>,
}

/// Compose the tape.
///
/// # Errors
/// Refuses an empty program, one outside the RAM BASIC leaves for it, an entry
/// outside the program, a name the tape can't hold, and a picture that isn't
/// SCREEN 2's.
pub fn build(options: &Options<'_>) -> Result<Built, Error> {
    let entry = check_code(
        options.code,
        options.load_address,
        options.entry,
        RAM_END,
        "tape",
    )?;
    if options.name.len() > NAME_LENGTH || options.name != tape_name(options.name) {
        return Err(Error::argument(format!(
            "tape name `{}` must be up to {NAME_LENGTH} plain ASCII characters, without quotes",
            options.name
        )));
    }
    let code = |name| {
        let contents = Contents::Binary {
            load_address: options.load_address,
            entry_address: entry,
            data: options.code.to_vec(),
        };
        (name, contents)
    };
    let (files, loader_source) = match &options.screen {
        None => (vec![code(options.name)], None),
        Some(screen) => {
            let [shapes, colours] = picture(screen.data)?;
            let source = loader(screen.border)?;
            let files = vec![
                (options.name, Contents::Text(msx_text(&source)?)),
                ("SHAPES", half(shapes, SHAPES)),
                ("COLOUR", half(colours, COLOURS)),
                code("CODE"),
            ];
            (files, Some(source))
        }
    };
    Ok(Built {
        bytes: tape(files, options.image)?,
        entry,
        loader_source,
    })
}

/// Check that a program lies between [`RAM_START`] and `ram_end`, and return
/// where it starts.
pub(crate) fn check_code(
    code: &[u8],
    load_address: u16,
    entry: Option<u16>,
    ram_end: u32,
    medium: &str,
) -> Result<u16, Error> {
    let length = code.len();
    if length == 0 {
        return Err(Error::input(0, "the CODE is empty"));
    }
    let load = u32::from(load_address);
    let end = load.saturating_add(u32::try_from(length).unwrap_or(u32::MAX));
    if load < RAM_START || end > ram_end {
        return Err(Error::build(format!(
            "{length} bytes of CODE at {load} end at {}; an MSX program loaded from {medium} must lie within {RAM_START}–{}",
            end - 1,
            ram_end - 1
        )));
    }
    let entry = entry.unwrap_or(load_address);
    if u32::from(entry) < load || u32::from(entry) >= end {
        return Err(Error::argument(format!(
            "entry {entry} is outside the CODE, which occupies {load}–{}",
            end - 1
        )));
    }
    Ok(entry)
}

/// The BASIC that sets the border's colour, if one was asked for.
pub(crate) fn border_line(border: Option<u8>) -> Result<Option<String>, Error> {
    match border {
        None => Ok(None),
        Some(colour @ 0..=15) => Ok(Some(format!("COLOR ,,{colour}"))),
        Some(colour) => Err(Error::argument(format!("colour {colour} is not 0–15"))),
    }
}

/// The BASIC program that shows the picture and starts the program.
fn loader(border: Option<u8>) -> Result<String, Error> {
    let mut lines: Vec<String> = border_line(border)?.into_iter().collect();
    lines.push("SCREEN 2".to_owned());
    lines.extend(std::iter::repeat_n("BLOAD\"CAS:\",R".to_owned(), 3));
    Ok((lines.iter().zip(1..))
        .map(|(line, n)| format!("{} {line}\n", n * 10))
        .collect())
}

/// The shapes and colours of a picture.
pub(crate) fn picture(data: &[u8]) -> Result<[&[u8]; 2], Error> {
    // BSAVE's header: a mark, then the first, last and start addresses.
    let body = match data {
        [0xfe, 0, 0, end_low, end_high, _, _, body @ ..]
            if usize::from(u16::from_le_bytes([*end_low, *end_high])) + 1 == body.len() =>
        {
            body
        }
        _ => data,
    };
    if body.len() == HALF * 2 {
        let (shapes, colours) = body.split_at(HALF);
        return Ok([shapes, colours]);
    }
    if !VRAM_LENGTHS.contains(&body.len()) {
        let [shown, all] = VRAM_LENGTHS;
        return Err(Error::input(
            0,
            format!(
                "an MSX picture is {} bytes of shapes and colours, or {shown} or {all} of video RAM; this one is {}",
                HALF * 2,
                body.len()
            ),
        ));
    }
    // SCREEN 2 gives each place on the screen a shape of its own, and the
    // loader leaves that as it is.
    let names = &body[NAMES..NAMES + 0x300];
    if names.iter().zip((0..=255u8).cycle()).any(|(a, b)| *a != b) {
        return Err(Error::input(
            0,
            "the picture places its shapes in an order of its own; the loader needs SCREEN 2's",
        ));
    }
    Ok([&body[SHAPES..SHAPES + HALF], &body[COLOURS..COLOURS + HALF]])
}

/// Half a picture, with the code that copies it to `video` and goes back to
/// BASIC.
fn half(data: &[u8], video: usize) -> Contents {
    let entry_address = BUFFER + HALF as u16;
    let mut data = data.to_vec();
    for (opcode, value) in [
        (0x21, BUFFER),       // LD HL
        (0x11, video as u16), // LD DE
        (0x01, HALF as u16),  // LD BC
        (0xc3, LDIRVM),       // JP
    ] {
        data.push(opcode);
        data.extend(value.to_le_bytes());
    }
    Contents::Binary {
        load_address: BUFFER,
        entry_address,
        data,
    }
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

/// A tape of these files, each with its name.
pub(crate) fn tape(files: Vec<(&str, Contents)>, image: Image) -> Result<Vec<u8>, Error> {
    let mut records = Vec::new();
    for (name, contents) in files {
        let file = CassetteFile {
            name: name.as_bytes().to_vec(),
            contents,
        };
        records.extend(file.to_records().map_err(|e| Error::build(e.to_string()))?);
    }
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
            screen: None,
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

    fn vram(length: usize) -> Vec<u8> {
        let mut vram = vec![0; length];
        vram[..HALF].fill(1);
        for (i, name) in vram[NAMES..NAMES + 0x300].iter_mut().enumerate() {
            *name = i as u8;
        }
        vram[COLOURS..COLOURS + HALF].fill(2);
        vram
    }

    #[test]
    fn a_loading_screen_comes_in_halves_between_a_loader_and_the_program() {
        let video = vram(0x4000);
        let mut o = options(&[0xc9]);
        o.screen = Some(Screen {
            data: &video,
            border: Some(1),
        });
        let built = build(&o).unwrap();
        let source = "10 COLOR ,,1\n20 SCREEN 2\n30 BLOAD\"CAS:\",R\n\
                      40 BLOAD\"CAS:\",R\n50 BLOAD\"CAS:\",R\n";
        assert_eq!(built.loader_source.as_deref(), Some(source));
        let files: Vec<CassetteFile> = CassetteFile::read_all(&read_cas(&built.bytes).unwrap())
            .into_iter()
            .collect::<Result<_, _>>()
            .unwrap();
        let names: Vec<_> = files.iter().map(|f| f.name.as_slice()).collect();
        assert_eq!(names, [&b"GAME"[..], b"SHAPES", b"COLOUR", b"CODE"]);
        let text = source.replace('\n', "\r\n").into_bytes();
        assert_eq!(files[0].contents, Contents::Text(text));
        let half = |value: u8, video: u8| Contents::Binary {
            load_address: 0xc100,
            entry_address: 0xd900,
            data: [
                &[value; HALF][..],
                &[0x21, 0x00, 0xc1, 0x11, 0x00, video, 0x01, 0x00, 0x18],
                &[0xc3, 0x5c, 0x00],
            ]
            .concat(),
        };
        assert_eq!(files[1].contents, half(1, 0));
        assert_eq!(files[2].contents, half(2, 0x20));
    }

    #[test]
    fn a_picture_comes_with_or_without_the_rest_of_video_ram() {
        let short = [vec![1; HALF], vec![2; HALF]].concat();
        let saved = |body: Vec<u8>| {
            let end = (body.len() as u16 - 1).to_le_bytes();
            [&[0xfe, 0, 0, end[0], end[1], 0, 0][..], &body].concat()
        };
        for data in [
            short.clone(),
            vram(0x3800),
            vram(0x4000),
            saved(short.clone()),
            saved(vram(0x3800)),
            saved(vram(0x4000)),
        ] {
            let [shapes, colours] = picture(&data).unwrap();
            assert!(shapes == vec![1; HALF] && colours == vec![2; HALF]);
        }
        let refusal = |data: &[u8]| picture(data).unwrap_err().message;
        assert!(refusal(&short[1..]).contains("this one is 12287"));
        let mut shuffled = vram(0x3800);
        shuffled[NAMES] = 1;
        assert!(refusal(&shuffled).contains("order of its own"));
        let mut o = options(&[0xc9]);
        o.screen = Some(Screen {
            data: &short,
            border: Some(16),
        });
        assert!(build(&o).unwrap_err().message.contains("colour 16"));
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
