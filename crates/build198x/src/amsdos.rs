//! Master an Amstrad CPC disc whose program `RUN"DISC` starts
//! (`build198x amsdos`).
//!
//! The CPC starts nothing by itself, so the player types that one command.
//! Without a loading screen the disc holds one file. With one it holds the
//! same three files a tape does: a BASIC loader, the screen and the program.
//!
//! The disc layout belongs to `format198x-amstrad-cpc-dsk`. This module checks
//! that the program fits below the disc system's workspace.

use crate::basic::{CpcBasic, Error, Machine, cpc_text, lint};
use crate::tape::amstrad_cpc::{
    CODE_NAME, RAM_START, SCREEN_NAME, SCREEN_START, Screen, check_screen, loader,
};
use format198x_amstrad_cpc_bas as bas;
use format198x_amstrad_cpc_dsk::amsdos::{Contents, File, master};

/// One past the last address a program can load at. AMSDOS keeps its own data
/// from here up on a CPC664 and CPC6128, where a program that reached further
/// never started.
pub const RAM_END: u32 = 0xa700;

/// Bytes a BASIC program can fill, from `&0170` to `HIMEM`, which is `&A67B`
/// with a disc drive.
pub const BASIC_LENGTH: usize = 0xa67c - 0x0170;

/// The name `RUN"DISC` looks for.
pub const DEFAULT_NAME: &str = "DISC";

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
    /// A numbered Locomotive BASIC listing.
    Basic {
        /// The listing.
        source: &'a str,
        /// The version it is for.
        dialect: CpcBasic,
        /// Whether to store it as plain text, as `SAVE"name",A` does.
        ascii: bool,
    },
}

/// A mastered disc and what went onto it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// The `.dsk` bytes.
    pub bytes: Vec<u8>,
    /// The files, in order, with their lengths.
    pub files: Vec<(String, usize)>,
    /// What the player types.
    pub run: String,
}

/// Compose the disc. `name` is what the player types after `RUN"`.
///
/// # Errors
/// Refuses a program outside the RAM a disc can load into, an entry outside the
/// program, a name that is not up to eight capitals and digits, a listing that
/// fails lint, and a screen or palette that doesn't fit its mode.
pub fn build(program: &Program<'_>, name: &str) -> Result<Built, Error> {
    if name.is_empty()
        || name.len() > 8
        || !(name.bytes()).all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    {
        return Err(Error::argument(format!(
            "disc name `{name}` must be 1 to 8 capital letters and digits"
        )));
    }
    let basic = |source, dialect| -> Result<Vec<u8>, Error> {
        if let Some(first) = lint::check(Machine::AmstradCpc(dialect), source)?.first() {
            return Err(Error::input(first.line, first.message.clone()));
        }
        let program = bas::tokenise(dialect, source)?.bytes;
        if program.len() > BASIC_LENGTH {
            return Err(Error::build(format!(
                "the BASIC program is {} bytes; a CPC with a disc has room for {BASIC_LENGTH}",
                program.len()
            )));
        }
        Ok(program)
    };
    let stored;
    let files = match *program {
        Program::Basic {
            source,
            dialect,
            ascii,
        } => {
            stored = basic(source, dialect)?;
            if ascii {
                let text = cpc_text(dialect, source)?;
                return finish(name, &[(name.to_owned(), Contents::Text(&text))]);
            }
            vec![(format!("{name}.BAS"), Contents::Basic(&stored))]
        }
        Program::Code {
            code,
            load_address,
            entry,
            screen,
        } => {
            let entry = check_code(code, load_address, entry)?;
            let program = Contents::Binary {
                data: code,
                load: load_address,
                entry,
            };
            match screen {
                None => vec![(format!("{name}.BIN"), program)],
                Some(screen) => {
                    check_screen(&screen)?;
                    // The CPC looks for a `.BAS` first, so the loader would
                    // load itself.
                    if [SCREEN_NAME, CODE_NAME].contains(&name) {
                        return Err(Error::argument(format!(
                            "disc name `{name}` is one the loading screen uses"
                        )));
                    }
                    stored = basic(&loader(&screen), CpcBasic::V1_0)
                        .map_err(|e| Error::build(format!("the loader: {}", e.message)))?;
                    let picture = Contents::Binary {
                        data: screen.data,
                        load: SCREEN_START,
                        entry: SCREEN_START,
                    };
                    vec![
                        (format!("{name}.BAS"), Contents::Basic(&stored)),
                        (format!("{SCREEN_NAME}.BIN"), picture),
                        (format!("{CODE_NAME}.BIN"), program),
                    ]
                }
            }
        }
    };
    finish(name, &files)
}

fn finish(name: &str, files: &[(String, Contents<'_>)]) -> Result<Built, Error> {
    let on_disc: Vec<File<'_>> = (files.iter())
        .map(|(name, contents)| File {
            name,
            contents: *contents,
        })
        .collect();
    Ok(Built {
        bytes: master(&on_disc).map_err(Error::build)?,
        files: (files.iter())
            .map(|(name, contents)| {
                let (Contents::Basic(data) | Contents::Text(data) | Contents::Binary { data, .. }) =
                    contents;
                (name.clone(), data.len())
            })
            .collect(),
        run: format!("RUN\"{name}"),
    })
}

/// Check where a machine-code program goes, and return where it starts.
fn check_code(code: &[u8], load_address: u16, entry: Option<u16>) -> Result<u16, Error> {
    if code.is_empty() {
        return Err(Error::input(0, "the CODE is empty"));
    }
    let load = u32::from(load_address);
    let end = load.saturating_add(u32::try_from(code.len()).unwrap_or(u32::MAX));
    if load < RAM_START || end > RAM_END {
        return Err(Error::build(format!(
            "{} bytes of CODE at {load} end at {}; a CPC program loaded from disc must lie within {RAM_START}–{}",
            code.len(),
            end - 1,
            RAM_END - 1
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

    fn code(code: &[u8], load_address: u16) -> Program<'_> {
        Program::Code {
            code,
            load_address,
            entry: None,
            screen: None,
        }
    }

    fn listing(source: &str, ascii: bool) -> Program<'_> {
        Program::Basic {
            source,
            dialect: CpcBasic::V1_0,
            ascii,
        }
    }

    #[test]
    fn a_program_is_one_file_that_run_finds() {
        let expected = |name, contents| master(&[File { name, contents }]).unwrap();
        let built = build(&code(&[0, 0xc9], 0x4000), "DISC").unwrap();
        let binary = Contents::Binary {
            data: &[0, 0xc9],
            load: 0x4000,
            entry: 0x4000,
        };
        assert_eq!(built.bytes, expected("DISC.BIN", binary));
        assert_eq!(built.run, "RUN\"DISC");

        let source = "10 PRINT \"HI\"\n";
        let built = build(&listing(source, false), "GAME").unwrap();
        let stored = bas::tokenise(CpcBasic::V1_0, source).unwrap().bytes;
        assert_eq!(built.bytes, expected("GAME.BAS", Contents::Basic(&stored)));
        let built = build(&listing(source, true), "GAME").unwrap();
        let text = Contents::Text(b"10 PRINT \"HI\"\r\n");
        assert_eq!(built.bytes, expected("GAME", text));
        assert_eq!(built.files, [("GAME".to_owned(), 15)]);
        assert_eq!(
            build(&listing("PRINT\n", false), "GAME").unwrap_err().line,
            1
        );
    }

    #[test]
    fn a_loading_screen_uses_the_tapes_loader() {
        let picture = vec![0x5a; 0x4000];
        let screen = Screen {
            data: &picture,
            mode: 1,
            palette: &[],
            border: Some(0),
        };
        let program = Program::Code {
            code: &[0xc9],
            load_address: 0x4000,
            entry: None,
            screen: Some(screen),
        };
        let built = build(&program, "DISC").unwrap();
        let names: Vec<_> = built.files.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(names, ["DISC.BAS", "SCREEN.BIN", "CODE.BIN"]);
        let stored = bas::tokenise(CpcBasic::V1_0, &loader(&screen)).unwrap();
        assert_eq!(built.files[0].1, stored.bytes.len());
        assert!(build(&program, "CODE").is_err());
        assert!(build(&program, "SCREEN").is_err());
        assert!(build(&code(&[0xc9], 0x4000), "CODE").is_ok());
    }

    #[test]
    fn a_program_must_fit_below_the_disc_system() {
        let all = vec![0; 0xa700 - 0x40];
        assert!(build(&code(&all, 0x40), "DISC").is_ok());
        let refused = build(&code(&all, 0x41), "DISC").unwrap_err().message;
        assert!(refused.contains("64–42751"), "{refused}");
        assert!(build(&code(&[0xc9], 0x3f), "DISC").is_err());
        assert!(build(&code(&[], 0x4000), "DISC").is_err());
        let lines = |n: usize| -> String {
            (1..=n)
                .map(|n| format!("{n} REM {}\n", "A".repeat(200)))
                .collect()
        };
        assert!(build(&listing(&lines(200), false), "DISC").is_ok());
        let refused = build(&listing(&lines(205), false), "DISC").unwrap_err();
        assert!(refused.message.contains("room for 42252"), "{refused}");
    }

    #[test]
    fn names_are_ones_a_player_can_type() {
        for (name, ok) in [
            ("G", true),
            ("GAME2027", true),
            ("NINECHARS", false),
            ("", false),
            ("game", false),
            ("A.B", false),
            ("MY GAME", false),
        ] {
            assert_eq!(build(&code(&[0xc9], 0x4000), name).is_ok(), ok, "{name}");
        }
    }
}
