//! Master an MSX disk that starts by itself (`build198x msxdos`).
//!
//! An MSX with a disk system runs a BASIC program called `AUTOEXEC.BAS` when it
//! starts. That is either the listing itself, or a loader for a machine-code
//! program and its loading screen.
//!
//! The disk's layout belongs to `format198x-fat12`. This module decides what goes
//! on it, supplies the boot sector's code, and checks that the program fits
//! below the memory the disk system takes.

use crate::basic::{Error, Machine, lint, msx_text};
use crate::tape::microsoft_msx1::{
    COLOURS, HALF, NAMES, RAM_START, SHAPES, Screen, border_line, check_code, picture,
};
use format198x_fat12::{Disk, File, Layout};
use format198x_microsoft_msx_bas as bas;

/// One past the last address a program can load at. The disk system lowers
/// BASIC's stack, which reaches down to `$DB05` while it loads (measured on a
/// CF-3300).
pub const RAM_END: u32 = 0xdb00;

/// The file an MSX runs when it starts.
const STARTUP: &str = "AUTOEXEC.BAS";
const PICTURE: &str = "TITLE.SC2";
const CODE: &str = "GAME.BIN";

/// Marks a file `BLOAD` can read, and one holding a stored BASIC program.
const BINARY_MARK: u8 = 0xfe;
const PROGRAM_MARK: u8 = 0xff;
/// Ends a plain-text file.
const END_OF_TEXT: u8 = 0x1a;

/// Where the sprites' positions sit in video RAM in SCREEN 2, 32 of 4 bytes.
const SPRITES: usize = 0x1b00;
/// A line below the bottom of the screen, where SCREEN 2 puts unused sprites.
const OFF_SCREEN: u8 = 209;

/// How many sides of the disk to use, at 360 KB each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sides {
    /// 360 KB, which every 3.5-inch MSX drive reads.
    One,
    /// 720 KB, for a double-sided drive.
    Two,
}

/// What the disk starts.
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
    /// A numbered MSX BASIC listing.
    Basic {
        /// The listing.
        source: &'a str,
        /// Whether to store it as plain text, as `SAVE"name",A` does.
        ascii: bool,
    },
}

/// A mastered disk and what went onto it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// The `.dsk` bytes.
    pub bytes: Vec<u8>,
    /// The files, in order, with their lengths.
    pub files: Vec<(String, usize)>,
}

/// Compose the disk.
///
/// # Errors
/// Refuses a program outside the RAM a disk can load into, an entry outside the
/// program, a listing that fails lint or doesn't fit, and a picture that isn't
/// one for SCREEN 2.
pub fn build(program: &Program<'_>, sides: Sides) -> Result<Built, Error> {
    let mut disk = Disk::new(match sides {
        Sides::One => Layout::SINGLE_SIDED_360K,
        Sides::Two => Layout::DOUBLE_SIDED_720K,
    });
    boot_code(&mut disk.boot);
    let mut add = |name, data| -> Result<(), Error> {
        disk.files.push(File::new(name, data).map_err(refused)?);
        Ok(())
    };
    match *program {
        Program::Basic { source, ascii } => {
            if let Some(first) = lint::check(Machine::MicrosoftMsx1, source)?.first() {
                return Err(Error::input(first.line, first.message.clone()));
            }
            let stored = stored_basic(source)?;
            let room = (RAM_END - RAM_START) as usize;
            if stored.len() > room {
                return Err(Error::build(format!(
                    "the BASIC program is {} bytes; an MSX with a disk has room for {room}",
                    stored.len()
                )));
            }
            add(
                STARTUP,
                if ascii {
                    let mut text = msx_text(source)?;
                    text.push(END_OF_TEXT);
                    text
                } else {
                    stored
                },
            )?;
        }
        Program::Code {
            code,
            load_address,
            entry,
            screen,
        } => {
            let entry = check_code(code, load_address, entry, RAM_END, "disk")?;
            add(STARTUP, stored_basic(&loader(screen.as_ref())?)?)?;
            if let Some(screen) = screen {
                add(PICTURE, binary(0, 0, &video_ram(screen.data)?))?;
            }
            add(CODE, binary(load_address, entry, code))?;
        }
    }
    Ok(Built {
        bytes: disk.write().map_err(refused)?,
        files: (disk.files.iter())
            .map(|file| (file.full_name(), file.data.len()))
            .collect(),
    })
}

fn refused(error: format198x_fat12::Error) -> Error {
    Error::build(error.to_string())
}

/// The disk ROM calls `$C01E`, 30 bytes into the boot sector, once to let a disk
/// take over and again to start MSX-DOS. Returning both times leads to BASIC.
fn boot_code(boot: &mut [u8]) {
    const RET: u8 = 0xc9;
    // The jump marks the sector as a boot sector. MSX ROMs never follow it.
    boot[..3].copy_from_slice(&[0xeb, 0xfe, 0x90]);
    boot[3..11].copy_from_slice(b"BUILD198");
    boot[30] = RET;
}

fn stored_basic(source: &str) -> Result<Vec<u8>, Error> {
    let mut stored = vec![PROGRAM_MARK];
    let program = bas::tokenise(source)?.bytes;
    if source.lines().all(|line| line.trim().is_empty()) {
        return Err(Error::input(0, "Enter at least one numbered BASIC line"));
    }
    stored.extend(program);
    Ok(stored)
}

fn loader(screen: Option<&Screen<'_>>) -> Result<String, Error> {
    let mut lines = Vec::new();
    if let Some(screen) = screen {
        lines.extend(border_line(screen.border)?);
        lines.push("SCREEN 2".to_owned());
        lines.push(format!("BLOAD\"{PICTURE}\",S"));
    }
    lines.push(format!("BLOAD\"{CODE}\",R"));
    Ok((lines.iter().zip(1..))
        .map(|(line, n)| format!("{} {line}\n", n * 10))
        .collect())
}

/// A picture as SCREEN 2 keeps it in video RAM, with no sprites showing.
fn video_ram(data: &[u8]) -> Result<Vec<u8>, Error> {
    let [shapes, colours] = picture(data)?;
    let mut video = vec![0; COLOURS + HALF];
    video[SHAPES..SHAPES + HALF].copy_from_slice(shapes);
    for (name, value) in video[NAMES..SPRITES].iter_mut().zip((0..=255u8).cycle()) {
        *name = value;
    }
    for sprite in 0..32 {
        video[SPRITES + sprite * 4] = OFF_SCREEN;
    }
    video[COLOURS..].copy_from_slice(colours);
    Ok(video)
}

/// A file as `BSAVE` writes it: a mark, the first, last and start addresses,
/// then the data.
fn binary(load_address: u16, entry: u16, data: &[u8]) -> Vec<u8> {
    let last = usize::from(load_address) + data.len() - 1;
    let mut file = vec![BINARY_MARK];
    for address in [load_address, last as u16, entry] {
        file.extend(address.to_le_bytes());
    }
    file.extend(data);
    file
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

    fn files(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
        (Disk::read(bytes).unwrap().files.into_iter())
            .map(|file| (file.full_name(), file.data))
            .collect()
    }

    #[test]
    fn a_program_starts_from_a_basic_loader() {
        let built = build(&code(&[0, 0xc9], 0x9000), Sides::One).unwrap();
        assert_eq!(built.bytes.len(), 360 * 1024);
        assert_eq!(built.bytes[..3], [0xeb, 0xfe, 0x90]);
        assert_eq!(built.bytes[30], 0xc9);
        let files = files(&built.bytes);
        let loader = stored_basic("10 BLOAD\"GAME.BIN\",R\n").unwrap();
        assert_eq!(files[0], ("AUTOEXEC.BAS".to_owned(), loader));
        let program = vec![0xfe, 0x00, 0x90, 0x01, 0x90, 0x00, 0x90, 0, 0xc9];
        assert_eq!(files[1], ("GAME.BIN".to_owned(), program));
        assert_eq!(files.len(), 2);

        let two = build(&code(&[0, 0xc9], 0x9000), Sides::Two).unwrap();
        assert_eq!(two.bytes.len(), 720 * 1024);
        assert_eq!(two.files, built.files);
    }

    #[test]
    fn a_listing_is_the_startup_file() {
        let basic = |source, ascii| build(&Program::Basic { source, ascii }, Sides::One);
        // The bytes a CF-3300's own SAVE wrote for this line.
        let stored = [
            0xff, 0x0c, 0x80, 0x0a, 0x00, 0x91, 0x20, b'"', b'H', b'I', b'"', 0, 0, 0,
        ];
        let source = "10 PRINT \"HI\"\n";
        let built = basic(source, false).unwrap();
        assert_eq!(files(&built.bytes), [(STARTUP.to_owned(), stored.to_vec())]);
        let built = basic(source, true).unwrap();
        let text = b"10 PRINT \"HI\"\r\n\x1a".to_vec();
        assert_eq!(files(&built.bytes), [(STARTUP.to_owned(), text)]);
        assert_eq!(basic("PRINT\n", false).unwrap_err().line, 1);
        assert!(basic("\n", false).is_err());
        let long: String = (1..=120)
            .map(|n| format!("{n} REM {}\n", "A".repeat(200)))
            .collect();
        let refused = basic(&long, false).unwrap_err();
        assert!(refused.message.contains("room for 23296"), "{refused}");
    }

    #[test]
    fn a_loading_screen_is_an_sc2_file_without_sprites() {
        let mut data = vec![0x5a; HALF];
        data.extend([0xf1; HALF]);
        let program = Program::Code {
            code: &[0xc9],
            load_address: 0x9000,
            entry: None,
            screen: Some(Screen {
                data: &data,
                border: Some(1),
            }),
        };
        let files = files(&build(&program, Sides::One).unwrap().bytes);
        let source = "10 COLOR ,,1\n20 SCREEN 2\n30 BLOAD\"TITLE.SC2\",S\n40 BLOAD\"GAME.BIN\",R\n";
        assert_eq!(files[0].1, stored_basic(source).unwrap());
        assert_eq!(files[1].0, "TITLE.SC2");
        let video = &files[1].1;
        assert_eq!(video[..7], [0xfe, 0, 0, 0xff, 0x37, 0, 0]);
        assert_eq!(video[7 + 0x1b00], OFF_SCREEN);
        // The tape accepts the file, so the picture inside is the same.
        assert_eq!(picture(video).unwrap().concat(), data);
    }

    #[test]
    fn a_program_must_fit_below_the_disk_system() {
        let all = vec![0; 0xdb00 - 0x8000];
        assert!(build(&code(&all, 0x8000), Sides::One).is_ok());
        let refused = build(&code(&all, 0x8001), Sides::One).unwrap_err().message;
        assert!(refused.contains("loaded from disk"), "{refused}");
        assert!(refused.contains("32768–56063"), "{refused}");
        assert!(build(&code(&[0xc9], 0x7fff), Sides::One).is_err());
        assert!(build(&code(&[], 0x9000), Sides::One).is_err());
    }
}
