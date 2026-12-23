//! Master a BBC Micro program tape (`build198x tape --machine
//! acorn-bbc-micro`), in the cassette format MOS itself writes.
//!
//! Without a loading screen it is one machine-code file, which `*RUN` loads
//! and starts. With one it is three files: a BASIC loader, which `CHAIN`
//! starts, then the screen and the program.
//!
//! The cassette layout and the UEF container belong to
//! `format198x-acorn-uef`. This module checks that the program fits between
//! MOS's workspace and the screen. A BASIC listing takes the other route,
//! [`crate::basic`], and is started with `CHAIN`.

use crate::basic::{Error, Machine, bbc_tape_name, lint};
use format198x_acorn_bbc_micro_bas as bas;
use format198x_acorn_uef::{Uef, cassette::CassetteFile};

/// The lowest address a program can load at: MOS and the cassette system use
/// the RAM below (*The Advanced User Guide for the BBC Micro*, chapter 11).
pub const RAM_START: u32 = 0x0e00;

/// One past the last address a program can load at when it has no loading
/// screen: the MODE 7 screen, which a BBC Micro starts in and which shows the
/// loading messages.
pub const RAM_END: u32 = 0x7c00;

/// Bytes in a cassette block.
const BLOCK_LENGTH: usize = 256;

/// The top half of each address in the header. It sends the file to the BBC
/// Micro's own memory, not to a second processor's (OSBYTE 130).
pub(crate) const IO_PROCESSOR: u32 = 0xffff_0000;

/// The load and execution addresses BASIC II's `SAVE` gives a program.
const BASIC_LOAD: u32 = IO_PROCESSOR | 0x0e00;
pub(crate) const BASIC_EXECUTION: u32 = IO_PROCESSOR | 0x8023;

/// The names the loader looks for.
pub(crate) const SCREEN_NAME: &str = "SCREEN";
pub(crate) const CODE_NAME: &str = "CODE";

/// A screen mode's memory and colours (*The Advanced User Guide for the BBC
/// Micro*, 1983).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mode {
    /// 0 to 7.
    pub number: u8,
    /// Where its screen starts. It runs to `&7FFF`.
    pub start: u16,
    /// The bytes it shows, which are fewer than it holds in modes 3, 6 and 7.
    pub shown: usize,
    /// How many colours it has; 0 for MODE 7, which has no palette.
    pub colours: usize,
}

impl Mode {
    /// The mode with this number.
    #[must_use]
    pub const fn from_number(number: u8) -> Option<Self> {
        let (start, shown, colours) = match number {
            0 => (0x3000, 20480, 2),
            1 => (0x3000, 20480, 4),
            2 => (0x3000, 20480, 16),
            3 => (0x4000, 16000, 2),
            4 => (0x5800, 10240, 2),
            5 => (0x5800, 10240, 4),
            6 => (0x6000, 8000, 2),
            7 => (0x7c00, 1000, 0),
            _ => return None,
        };
        Some(Self {
            number,
            start,
            shown,
            colours,
        })
    }

    /// The bytes its screen memory holds.
    #[must_use]
    pub const fn length(self) -> usize {
        0x8000 - self.start as usize
    }
}

/// A picture to show while the program loads.
#[derive(Debug, Clone, Copy)]
pub struct Screen<'a> {
    /// Screen memory, from the mode's first byte.
    pub data: &'a [u8],
    /// The mode it is for.
    pub mode: Mode,
    /// The colour, 0 to 15, for each of the mode's logical colours; empty to
    /// keep the mode's own.
    pub palette: &'a [u8],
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
    /// The name it is started by: 1 to 10 characters.
    pub name: &'a str,
    /// A loading screen, if it has one.
    pub screen: Option<Screen<'a>>,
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
    /// The BASIC listing that leads a tape with a loading screen.
    pub loader_source: Option<String>,
}

/// Compose the tape.
///
/// # Errors
/// Refuses an empty program, one outside the RAM a tape can load into or
/// under its loading screen, an entry outside the program, a name the machine
/// could not look for, and a screen or palette that doesn't fit its mode.
pub fn build(options: &Options<'_>) -> Result<Built, Error> {
    let length = options.code.len();
    if length == 0 {
        return Err(Error::input(0, "the CODE is empty"));
    }
    let load = u32::from(options.load_address);
    let end = load.saturating_add(u32::try_from(length).unwrap_or(u32::MAX));
    let (ram_end, below) = match options.screen {
        Some(screen) => (
            u32::from(screen.mode.start),
            format!(", below the MODE {} screen", screen.mode.number),
        ),
        None => (RAM_END, String::new()),
    };
    if load < RAM_START || end > ram_end {
        return Err(Error::build(format!(
            "{length} bytes of CODE at {load} end at {}; a BBC Micro program loaded from tape must lie within {RAM_START}–{}{below}",
            end - 1,
            ram_end - 1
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
    let file = |name: &str, load_address, execution_address, data: &[u8]| CassetteFile {
        name: name.to_owned(),
        load_address,
        execution_address,
        locked: false,
        data: data.to_vec(),
    };
    let start = IO_PROCESSOR | u32::from(entry);
    let program = |name| file(name, IO_PROCESSOR | load, start, options.code);
    let (files, loader_source) = match options.screen {
        None => (vec![program(options.name)], None),
        Some(screen) => {
            check_screen(&screen)?;
            let source = loader(&screen);
            if let Some(first) = lint::check(Machine::AcornBbcMicro, &source)?.first() {
                return Err(Error::build(format!("the loader: {}", first.message)));
            }
            let basic = bas::tokenise(&source)?.bytes;
            let at = IO_PROCESSOR | u32::from(screen.mode.start);
            let files = vec![
                file(options.name, BASIC_LOAD, BASIC_EXECUTION, &basic),
                file(SCREEN_NAME, at, at, screen.data),
                program(CODE_NAME),
            ];
            (files, Some(source))
        }
    };
    let mut tape = Uef::new(10, 0);
    for file in files {
        let chunks = file.to_chunks().map_err(|e| Error::build(e.to_string()))?;
        tape.chunks.extend(chunks);
    }
    Ok(Built {
        bytes: tape.encode().map_err(|e| Error::build(e.to_string()))?,
        entry,
        blocks: length.div_ceil(BLOCK_LENGTH),
        loader_source,
    })
}

pub(crate) fn check_screen(screen: &Screen<'_>) -> Result<(), Error> {
    let (mode, length) = (screen.mode, screen.data.len());
    if length != mode.length() && length != mode.shown {
        let shown = if mode.shown == mode.length() {
            String::new()
        } else {
            format!(", or the {} it shows", mode.shown)
        };
        return Err(Error::input(
            0,
            format!(
                "a MODE {} screen is {} bytes{shown}; this one is {length}",
                mode.number,
                mode.length()
            ),
        ));
    }
    if !screen.palette.is_empty() && screen.palette.len() != mode.colours {
        return Err(Error::argument(match mode.colours {
            0 => "MODE 7 has no palette".to_owned(),
            n => format!(
                "MODE {} has {n} colours; the palette gives {}",
                mode.number,
                screen.palette.len()
            ),
        }));
    }
    if let Some(colour) = screen.palette.iter().find(|c| **c > 15) {
        return Err(Error::argument(format!("colour {colour} is not 0–15")));
    }
    Ok(())
}

/// The BASIC program that shows the screen and starts the program. `VDU 23,1,0`
/// hides the cursor, and `*OPT 1,0` stops the filing system, tape or disc,
/// printing over the picture.
pub(crate) fn loader(screen: &Screen<'_>) -> String {
    let mut lines = vec![
        format!("MODE {}", screen.mode.number),
        "VDU 23,1,0;0;0;0;".to_owned(),
    ];
    lines.extend(
        (screen.palette.iter().enumerate())
            .map(|(logical, colour)| format!("VDU 19,{logical},{colour},0,0,0")),
    );
    lines.push("*OPT 1,0".to_owned());
    lines.push(format!("*LOAD {SCREEN_NAME}"));
    lines.push(format!("*RUN {CODE_NAME}"));
    (lines.iter().zip(1..))
        .map(|(line, n)| format!("{:5} {line}\n", n * 10))
        .collect()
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
            screen: None,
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

    fn screen(data: &[u8], number: u8) -> Screen<'_> {
        Screen {
            data,
            mode: Mode::from_number(number).unwrap(),
            palette: &[],
        }
    }

    #[test]
    fn a_loading_screen_brings_a_loader_and_three_files() {
        let picture = vec![0x5a; 10240];
        let mut o = options(&[0xea, 0x60]);
        o.entry = Some(0x1901);
        o.screen = Some(Screen {
            palette: &[0, 4, 6, 7],
            ..screen(&picture, 5)
        });
        let built = build(&o).unwrap();
        assert_eq!(
            built.loader_source.as_deref(),
            Some(concat!(
                "   10 MODE 5\n",
                "   20 VDU 23,1,0;0;0;0;\n",
                "   30 VDU 19,0,0,0,0,0\n",
                "   40 VDU 19,1,4,0,0,0\n",
                "   50 VDU 19,2,6,0,0,0\n",
                "   60 VDU 19,3,7,0,0,0\n",
                "   70 *OPT 1,0\n",
                "   80 *LOAD SCREEN\n",
                "   90 *RUN CODE\n",
            ))
        );
        let tape = Uef::parse(&built.bytes).unwrap();
        let files = CassetteFile::read_all(&tape.chunks).unwrap();
        let summary: Vec<_> = files
            .iter()
            .map(|f| (f.name.as_str(), f.load_address, f.execution_address))
            .collect();
        assert_eq!(
            summary,
            [
                ("GAME", 0xffff_0e00, 0xffff_8023),
                ("SCREEN", 0xffff_5800, 0xffff_5800),
                ("CODE", 0xffff_1900, 0xffff_1901),
            ]
        );
        assert_eq!(files[1].data, picture);
        assert_eq!(files[2].data, [0xea, 0x60]);
    }

    #[test]
    fn a_program_must_fit_below_its_loading_screen() {
        for (number, last) in [
            (0, 0x2fff),
            (3, 0x3fff),
            (4, 0x57ff),
            (6, 0x5fff),
            (7, 0x7bff),
        ] {
            let mode = Mode::from_number(number).unwrap();
            let picture = vec![0; mode.length()];
            let mut o = options(&[0x60]);
            o.screen = Some(screen(&picture, number));
            o.load_address = last;
            assert!(build(&o).is_ok(), "MODE {number} at {last:#x}");
            o.load_address = last + 1;
            let refused = build(&o).unwrap_err().message;
            assert!(refused.contains(&format!("MODE {number}")), "{refused}");
        }
    }

    #[test]
    fn a_screen_and_palette_must_suit_the_mode() {
        for (number, length, ok) in [
            (1, 20480, true),
            (1, 20479, false),
            (3, 16384, true),
            (3, 16000, true),
            (6, 8000, true),
            (7, 1000, true),
            (7, 1024, true),
            (7, 0, false),
        ] {
            let picture = vec![0; length];
            let mut o = options(&[0x60]);
            o.screen = Some(screen(&picture, number));
            assert_eq!(build(&o).is_ok(), ok, "{length} bytes in MODE {number}");
        }
        assert_eq!(Mode::from_number(8), None);
        let picture = vec![0; 20480];
        for (number, palette, ok) in [
            (0, &[4, 7][..], true),
            (1, &[4, 7], false),
            (1, &[0, 1, 2, 16], false),
            (1, &[0, 1, 2, 15], true),
        ] {
            let mut o = options(&[0x60]);
            o.screen = Some(Screen {
                palette,
                ..screen(&picture, number)
            });
            assert_eq!(build(&o).is_ok(), ok, "{palette:?} in MODE {number}");
        }
        let text = vec![0; 1000];
        let mut o = options(&[0x60]);
        o.screen = Some(Screen {
            palette: &[7],
            ..screen(&text, 7)
        });
        assert!(build(&o).unwrap_err().message.contains("no palette"));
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
