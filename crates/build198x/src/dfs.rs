//! Master a BBC Micro disc that starts its program with SHIFT and BREAK
//! (`build198x dfs`).
//!
//! The disc's boot option makes the filing system read `!BOOT` as if it were
//! typed. `!BOOT` is one line of text: `*RUN` for a machine-code program, or
//! `CHAIN` for a BASIC one. With a loading screen, it chains the same BASIC
//! loader a tape has.
//!
//! The disc layout belongs to `format198x-acorn-dfs`. This module checks that
//! the program fits between the filing system's workspace and the screen.

use crate::basic::{Error, Machine, lint};
use crate::tape::acorn_bbc_micro::{
    BASIC_EXECUTION, CODE_NAME, IO_PROCESSOR, RAM_END, SCREEN_NAME, Screen, check_screen, loader,
};
use format198x_acorn_bbc_micro_bas as bas;
use format198x_acorn_dfs::{Boot, EIGHTY_TRACKS, FORTY_TRACKS, File, NAME_LENGTH, Side};

/// The lowest address a program can load at. Acorn's DFS uses the RAM below,
/// and BASIC programs start here (*The Advanced Disk User Guide for the BBC
/// Microcomputer*, section 23.3).
pub const RAM_START: u32 = 0x1900;

/// The file SHIFT and BREAK start.
const BOOT_NAME: &str = "!BOOT";

/// What the disc starts.
#[derive(Debug, Clone, Copy)]
pub enum Program<'a> {
    /// An assembled program.
    Code {
        /// Its bytes.
        code: &'a [u8],
        /// Where it loads.
        load_address: u16,
        /// Where it starts; `None` for the load address.
        entry: Option<u16>,
        /// A picture to show while it loads.
        screen: Option<Screen<'a>>,
    },
    /// A numbered BBC BASIC listing.
    Basic(&'a str),
}

/// How many tracks the disc has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tracks {
    /// 100 KB.
    Forty,
    /// 200 KB.
    #[default]
    Eighty,
}

/// A mastered disc and what went onto it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// The `.ssd` bytes.
    pub bytes: Vec<u8>,
    /// The files, in order, with their lengths.
    pub files: Vec<(String, usize)>,
    /// The line `!BOOT` types.
    pub boot: String,
}

/// Compose the disc.
///
/// # Errors
/// Refuses a program outside the RAM a disc can load into or under its loading
/// screen, an entry outside the program, a name the filing system could not
/// look for, a title that is not up to 12 printable characters, a listing that
/// fails lint, and files that don't fit the disc.
pub fn build(
    program: &Program<'_>,
    name: &str,
    title: &str,
    tracks: Tracks,
) -> Result<Built, Error> {
    if name.is_empty() || disc_name(name) != name {
        return Err(Error::argument(format!(
            "disc name `{name}` must be 1 to {NAME_LENGTH} plain ASCII characters, without spaces, quotes or any of `#*.:|`"
        )));
    }
    if title.len() > 12 || !title.bytes().all(|b| (b' '..=b'~').contains(&b)) {
        return Err(Error::argument(format!(
            "title `{title}` must be up to 12 plain ASCII characters"
        )));
    }
    let run = format!("*RUN {name}");
    let chain = format!("CHAIN\"{name}\"");
    let (boot, files) = match program {
        Program::Basic(source) => (chain, vec![basic_file(name, source)?]),
        Program::Code {
            code,
            load_address,
            entry,
            screen,
        } => {
            let start = check_code(code, *load_address, *entry, screen.as_ref())?;
            let program = |name| file(name, u32::from(*load_address), u32::from(start), code);
            match screen {
                None => (run, vec![program(name)]),
                Some(screen) => {
                    check_screen(screen)?;
                    let at = u32::from(screen.mode.start);
                    let files = vec![
                        basic_file(name, &loader(screen))
                            .map_err(|e| Error::build(format!("the loader: {}", e.message)))?,
                        file(SCREEN_NAME, at, at, screen.data),
                        program(CODE_NAME),
                    ];
                    (chain, files)
                }
            }
        }
    };
    let mut side = Side::new(match tracks {
        Tracks::Forty => FORTY_TRACKS,
        Tracks::Eighty => EIGHTY_TRACKS,
    });
    side.title = title.as_bytes().to_vec();
    side.boot = Boot::Exec;
    side.files = vec![file(BOOT_NAME, 0, 0, format!("{boot}\r").as_bytes())];
    side.files.extend(files);
    // Two files can't share a name, so a program called `!BOOT`, or `SCREEN`
    // with a loading screen, is refused here.
    let bytes = side.write().map_err(|e| Error::argument(e.to_string()))?;
    Ok(Built {
        bytes,
        files: (side.files.iter())
            .map(|f| {
                let name = String::from_utf8_lossy(&f.name).into_owned();
                (name, f.data.len())
            })
            .collect(),
        boot,
    })
}

/// A name the filing system can look for: the first seven characters, with
/// each one it would read as something else replaced by `_`.
#[must_use]
pub fn disc_name(name: &str) -> String {
    name.chars()
        .take(NAME_LENGTH)
        .map(|c| match c {
            '"' | '#' | '*' | '.' | ':' | '|' => '_',
            '!'..='~' => c,
            _ => '_',
        })
        .collect()
}

/// A file in directory `$`, for the BBC Micro's own memory.
fn file(name: &str, load_address: u32, execution_address: u32, data: &[u8]) -> File {
    File {
        directory: b'$',
        name: name.as_bytes().to_vec(),
        load_address: IO_PROCESSOR | load_address,
        execution_address: IO_PROCESSOR | execution_address,
        locked: false,
        data: data.to_vec(),
    }
}

/// A listing as `SAVE` would store it.
fn basic_file(name: &str, source: &str) -> Result<File, Error> {
    if let Some(first) = lint::check(Machine::AcornBbcMicro, source)?.first() {
        return Err(Error::input(first.line, first.message.clone()));
    }
    let program = bas::tokenise(source)?.bytes;
    let end = RAM_START as usize + program.len();
    if end > RAM_END as usize {
        return Err(Error::build(format!(
            "the BASIC program is {} bytes; a BBC Micro with a disc has room for {}",
            program.len(),
            RAM_END - RAM_START
        )));
    }
    Ok(file(name, RAM_START, BASIC_EXECUTION, &program))
}

/// Check where a machine-code program goes, and return where it starts.
fn check_code(
    code: &[u8],
    load_address: u16,
    entry: Option<u16>,
    screen: Option<&Screen<'_>>,
) -> Result<u16, Error> {
    if code.is_empty() {
        return Err(Error::input(0, "the CODE is empty"));
    }
    let load = u32::from(load_address);
    let end = load.saturating_add(u32::try_from(code.len()).unwrap_or(u32::MAX));
    let (ram_end, below) = match screen {
        Some(screen) => (
            u32::from(screen.mode.start),
            format!(", below the MODE {} screen", screen.mode.number),
        ),
        None => (RAM_END, String::new()),
    };
    if load < RAM_START || end > ram_end {
        return Err(Error::build(format!(
            "{} bytes of CODE at {load} end at {}; a BBC Micro program loaded from disc must lie within {RAM_START}–{}{below}",
            code.len(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tape::acorn_bbc_micro::Mode;

    fn code(code: &[u8], load_address: u16) -> Program<'_> {
        Program::Code {
            code,
            load_address,
            entry: None,
            screen: None,
        }
    }

    fn master(program: &Program<'_>) -> Result<Built, Error> {
        build(program, "GAME", "MY GAME", Tracks::Eighty)
    }

    /// Each file's name, addresses and contents.
    fn files(built: &Built) -> Vec<(String, u32, u32, Vec<u8>)> {
        let side = Side::read(&built.bytes).unwrap();
        assert_eq!(side.boot, Boot::Exec);
        assert_eq!(side.title, b"MY GAME");
        (side.files.into_iter())
            .map(|f| {
                let name = f.full_name();
                (name, f.load_address, f.execution_address, f.data)
            })
            .collect()
    }

    #[test]
    fn boot_runs_a_machine_code_program() {
        let built = master(&Program::Code {
            code: &[0xea, 0x60],
            load_address: 0x1900,
            entry: Some(0x1901),
            screen: None,
        })
        .unwrap();
        assert_eq!(built.bytes.len(), 204_800);
        let [boot, game] = &files(&built)[..] else {
            panic!("two files")
        };
        assert_eq!(
            (boot.0.as_str(), &boot.3[..]),
            ("$.!BOOT", &b"*RUN GAME\r"[..])
        );
        let expected = (
            "$.GAME".to_owned(),
            0xffff_1900,
            0xffff_1901,
            vec![0xea, 0x60],
        );
        assert_eq!(*game, expected);
    }

    #[test]
    fn boot_chains_a_basic_program() {
        let source = "   10 PRINT \"HI\"\n";
        let built = master(&Program::Basic(source)).unwrap();
        let [boot, game] = &files(&built)[..] else {
            panic!("two files")
        };
        assert_eq!(boot.3, b"CHAIN\"GAME\"\r");
        assert_eq!((game.1, game.2), (0xffff_1900, 0xffff_8023));
        assert_eq!(game.3, bas::tokenise(source).unwrap().bytes);
        assert!(master(&Program::Basic("PRINT\n")).is_err());
    }

    #[test]
    fn a_loading_screen_uses_the_tapes_loader() {
        let picture = vec![0x5a; 10240];
        let screen = Screen {
            data: &picture,
            mode: Mode::from_number(5).unwrap(),
            palette: &[0, 4, 6, 7],
        };
        let built = master(&Program::Code {
            code: &[0x60],
            load_address: 0x57ff,
            entry: None,
            screen: Some(screen),
        })
        .unwrap();
        let found = files(&built);
        let names: Vec<_> = found.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(names, ["$.!BOOT", "$.GAME", "$.SCREEN", "$.CODE"]);
        assert_eq!(found[0].3, b"CHAIN\"GAME\"\r");
        assert_eq!(found[1].3, bas::tokenise(&loader(&screen)).unwrap().bytes);
        assert_eq!((found[2].1, &found[2].3), (0xffff_5800, &picture));
        let too_high = Program::Code {
            code: &[0x60],
            load_address: 0x5800,
            entry: None,
            screen: Some(screen),
        };
        assert!(master(&too_high).unwrap_err().message.contains("MODE 5"));
    }

    #[test]
    fn a_program_must_fit_above_the_filing_system() {
        let all = vec![0; 0x7c00 - 0x1900];
        assert!(master(&code(&all, 0x1900)).is_ok());
        let refused = master(&code(&all, 0x1901)).unwrap_err().message;
        assert!(refused.contains("6400–31743"), "{refused}");
        assert!(master(&code(&[0x60], 0x18ff)).is_err());
        assert!(master(&code(&[], 0x1900)).is_err());
        let line = format!("PRINT \"{}\"\n", "A".repeat(200));
        let listing = |lines: usize| -> String {
            (1..=lines)
                .map(|n| format!("{:5} {line}", n * 10))
                .collect()
        };
        assert!(master(&Program::Basic(&listing(100))).is_ok());
        assert!(master(&Program::Basic(&listing(130))).is_err());
    }

    #[test]
    fn names_and_titles_must_suit_the_filing_system() {
        let program = code(&[0x60], 0x1900);
        for (name, ok) in [
            ("G", true),
            ("SEVENCH", true),
            ("EIGHTCHR", false),
            ("", false),
            ("MY GAME", false),
            ("A.B", false),
            ("A#", false),
            ("!BOOT", false),
            ("!boot", false),
        ] {
            let built = build(&program, name, "", Tracks::Eighty);
            assert_eq!(built.is_ok(), ok, "{name}");
        }
        assert_eq!(disc_name("my.long game"), "my_long");
        for (title, ok) in [
            ("TWELVE CHARS", true),
            ("THIRTEEN CHAR", false),
            ("\t", false),
        ] {
            let built = build(&program, "GAME", title, Tracks::Eighty);
            assert_eq!(built.is_ok(), ok, "{title}");
        }
    }

    #[test]
    fn a_forty_track_disc_is_half_the_size() {
        let built = build(&code(&[0x60], 0x1900), "GAME", "", Tracks::Forty).unwrap();
        assert_eq!(built.bytes.len(), 102_400);
    }
}
