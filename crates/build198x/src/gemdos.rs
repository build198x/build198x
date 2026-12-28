//! Master an Atari ST disk that starts by itself (`build198x gemdos`).
//!
//! An ST runs every program in a folder called `AUTO` when it starts, in the order the
//! folder lists them. That is the caller's program, after a small one of ours that shows its
//! loading screen.
//!
//! The disk's layout belongs to `format198x-fat12`. This module decides what goes on it,
//! fills in the boot sector, and checks that the program is one TOS can load.

use crate::basic::Error;
use format198x_atari_st_degas as degas;
use format198x_atari_st_neochrome as neochrome;
use format198x_fat12::{Disk, File, Folder, Layout};

/// The folder an ST starts programs from.
const STARTUP: &str = "AUTO";
const PICTURE: &str = "TITLE.PRG";
const PROGRAM: &str = "GAME.PRG";

/// A program's first word, and the length of the header it starts.
const MAGIC: [u8; 2] = [0x60, 0x1a];
const HEADER: usize = 28;

/// What the boot sector's words must not add up to, or an ST would run it.
const EXECUTABLE: u16 = 0x1234;

/// How many sides of the disk to use, at 360 KB each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sides {
    /// 360 KB, which every ST drive reads.
    One,
    /// 720 KB, for a double-sided drive.
    Two,
}

/// A mastered disk and what went onto it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// The `.st` bytes.
    pub bytes: Vec<u8>,
    /// The files, in the order they run, with their lengths.
    pub files: Vec<(String, usize)>,
}

/// Compose the disk from a TOS program and, if there is one, a DEGAS or NEOchrome picture to
/// show while it loads.
///
/// # Errors
/// Refuses a file TOS couldn't load, one that doesn't fit, and a picture that isn't one for a
/// colour monitor.
pub fn build(program: &[u8], screen: Option<&[u8]>, sides: Sides) -> Result<Built, Error> {
    check_program(program)?;
    let mut auto = Folder::new(STARTUP).map_err(refused)?;
    if let Some(picture) = screen {
        let picture = title_program(picture)?;
        auto.files
            .push(File::new(PICTURE, picture).map_err(refused)?);
    }
    (auto.files).push(File::new(PROGRAM, program.to_vec()).map_err(refused)?);
    let files = (auto.files.iter())
        .map(|file| (format!("{STARTUP}/{}", file.full_name()), file.data.len()))
        .collect();

    let mut disk = Disk::new(match sides {
        Sides::One => Layout::SINGLE_SIDED_360K,
        Sides::Two => Layout::DOUBLE_SIDED_720K,
    });
    // TOS starts the sectors it formats with a jump like this one, for PCs.
    disk.boot[..8].copy_from_slice(b"\xe9\x00BLD198");
    disk.boot[8..11].copy_from_slice(&serial(&auto.files));
    disk.folders.push(auto);
    let mut bytes = disk.write().map_err(|error| match error {
        format198x_fat12::Error::Full(_) if sides == Sides::One => {
            Error::build(format!("{error} in 360 KB; try --sides 2"))
        }
        error => refused(error),
    })?;
    never_run(&mut bytes[..512]);
    Ok(Built { bytes, files })
}

fn refused(error: format198x_fat12::Error) -> Error {
    Error::build(error.to_string())
}

/// Changes a boot sector an ST would run. Ours holds no code.
fn never_run(sector: &mut [u8]) {
    if words_total(sector) == EXECUTABLE {
        sector[511] ^= 1;
    }
}

fn words_total(sector: &[u8]) -> u16 {
    let (words, _) = sector.as_chunks::<2>();
    (words.iter()).fold(0, |sum, word| sum.wrapping_add(u16::from_be_bytes(*word)))
}

/// The disk's serial number. TOS compares it to notice that a disk has been changed, so it
/// comes from what the disk holds.
fn serial(files: &[File]) -> [u8; 3] {
    let bytes = files.iter().flat_map(|file| &file.data);
    let hash = bytes.fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
    });
    let [a, b, c, d] = hash.to_be_bytes();
    [a ^ d, b, c]
}

/// Checks a program's header, and that every address TOS will fix up is inside it.
fn check_program(program: &[u8]) -> Result<(), Error> {
    if !program.starts_with(&MAGIC) || program.len() < HEADER {
        return Err(Error::input(
            0,
            "this isn't an Atari ST program; `asm198x --tos` makes one",
        ));
    }
    let long = |at: usize| -> Option<usize> {
        let bytes = program.get(at..at.checked_add(4)?)?;
        Some(u32::from_be_bytes(bytes.try_into().ok()?) as usize)
    };
    let damaged = || Error::input(0, "this Atari ST program is damaged or cut short");
    let lengths = || Some((long(2)?.checked_add(long(6)?)?, long(14)?));
    let (loaded, symbols) = lengths().ok_or_else(damaged)?;
    let end = (HEADER.checked_add(loaded))
        .and_then(|end| end.checked_add(symbols))
        .filter(|end| *end <= program.len())
        .ok_or_else(damaged)?;
    if loaded == 0 {
        return Err(Error::input(0, "this Atari ST program is empty"));
    }
    // A program marked as needing no fixing up may leave the table out.
    if program[26..HEADER] != [0, 0] {
        return Ok(());
    }
    let mut at = long(end).ok_or_else(damaged)?;
    if at == 0 {
        return Ok(());
    }
    let mut steps = program[end + 4..].iter();
    loop {
        if at % 2 == 1 || at + 4 > loaded {
            return Err(damaged());
        }
        // Each byte is the distance to the next address; 1 stands for 254 and more to come.
        loop {
            match steps.next().ok_or_else(damaged)? {
                0 => return Ok(()),
                1 => at += 254,
                step => {
                    at += usize::from(*step);
                    break;
                }
            }
        }
    }
}

/// Shows a picture and ends, leaving it on the screen while TOS loads the next program. The
/// palette and the screen follow it.
#[rustfmt::skip]
const SHOW: [u8; 80] = [
    0x3f, 0x3c, 0x00, 0x04,  // move.w #4,-(sp)      ; Getrez
    0x4e, 0x4e,              // trap #14
    0x54, 0x8f,              // addq.l #2,sp
    0x55, 0x40,              // subq.w #2,d0         ; a monochrome monitor
    0x67, 0x40,              // beq.s done           ; can't show it
    0x3f, 0x3c, 0x00, 0x01,  // move.w #mode,-(sp)   ; Setscreen: only the mode
    0x70, 0xff,              // moveq #-1,d0
    0x2f, 0x00,              // move.l d0,-(sp)
    0x2f, 0x00,              // move.l d0,-(sp)
    0x3f, 0x3c, 0x00, 0x05,  // move.w #5,-(sp)
    0x4e, 0x4e,              // trap #14
    0x4f, 0xef, 0x00, 0x0c,  // lea 12(sp),sp
    0x48, 0x7a, 0x00, 0x2e,  // pea palette(pc)
    0x3f, 0x3c, 0x00, 0x06,  // move.w #6,-(sp)      ; Setpalette, from the next frame
    0x4e, 0x4e,              // trap #14
    0x5c, 0x8f,              // addq.l #6,sp
    0x3f, 0x3c, 0x00, 0x25,  // move.w #37,-(sp)     ; Vsync, to still be here for it
    0x4e, 0x4e,              // trap #14
    0x54, 0x8f,              // addq.l #2,sp
    0x3f, 0x3c, 0x00, 0x02,  // move.w #2,-(sp)      ; Physbase
    0x4e, 0x4e,              // trap #14
    0x54, 0x8f,              // addq.l #2,sp
    0x22, 0x40,              // move.l d0,a1
    0x41, 0xfa, 0x00, 0x30,  // lea picture(pc),a0
    0x30, 0x3c, 0x1f, 0x3f,  // move.w #7999,d0
    0x22, 0xd8,              // copy: move.l (a0)+,(a1)+
    0x51, 0xc8, 0xff, 0xfc,  // dbra d0,copy
    0x42, 0x67,              // done: clr.w -(sp)    ; Pterm0
    0x4e, 0x41,              // trap #1
];
/// Where [`SHOW`] holds the screen mode.
const MODE: usize = 15;

/// A program that shows a DEGAS or NEOchrome picture.
fn title_program(picture: &[u8]) -> Result<Vec<u8>, Error> {
    let (mode, palette, screen) = read_picture(picture)?;
    let mut text = SHOW.to_vec();
    text[MODE] = mode;
    text.extend(palette.iter().flat_map(|colour| colour.to_be_bytes()));
    text.extend(screen);
    let mut program = MAGIC.to_vec();
    program.extend((text.len() as u32).to_be_bytes());
    // No data, BSS or symbols, and nothing to fix up.
    program.resize(HEADER, 0);
    program.extend(text);
    program.extend([0; 4]);
    Ok(program)
}

/// A picture's mode, palette and screen. The two formats have no signature, but NEOchrome's
/// length is its own.
fn read_picture(picture: &[u8]) -> Result<(u8, [u16; 16], Vec<u8>), Error> {
    let mono = || {
        Error::input(
            0,
            "the loading screen is for a monochrome monitor; use a low or medium resolution one",
        )
    };
    if picture.len() == neochrome::FILE_LEN {
        let picture = neochrome::decode(picture).map_err(|e| Error::input(0, e.to_string()))?;
        let mode = match picture.resolution {
            neochrome::Resolution::Low => 0,
            neochrome::Resolution::Medium => 1,
            neochrome::Resolution::High => return Err(mono()),
        };
        return Ok((mode, picture.palette, picture.screen));
    }
    let picture = degas::decode(picture).map_err(|e| {
        Error::input(
            0,
            format!("the loading screen can't be read as DEGAS or NEOchrome: {e}"),
        )
    })?;
    let mode = match picture.resolution {
        degas::Resolution::Low => 0,
        degas::Resolution::Medium => 1,
        degas::Resolution::High => return Err(mono()),
    };
    Ok((mode, picture.palette, picture.screen))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program of `text` whose addresses at `fixups` TOS would change.
    fn program(text: &[u8], fixups: &[u8]) -> Vec<u8> {
        let mut program = MAGIC.to_vec();
        program.extend((text.len() as u32).to_be_bytes());
        program.resize(HEADER, 0);
        program.extend(text);
        program.extend(fixups);
        program
    }

    fn plain() -> Vec<u8> {
        program(&[0x42, 0x67, 0x4e, 0x41], &[0; 4])
    }

    fn picture(mode: u8) -> Vec<u8> {
        let mut picture = vec![0, mode];
        picture.extend((0..16u16).flat_map(|n| (n * 0x11).to_be_bytes()));
        picture.extend([0x5a; 32_000]);
        picture
    }

    #[test]
    fn a_program_goes_in_the_auto_folder() {
        let built = build(&plain(), None, Sides::One).unwrap();
        assert_eq!(built.bytes.len(), 360 * 1024);
        assert_eq!(built.files, [("AUTO/GAME.PRG".to_owned(), 36)]);
        let disk = Disk::read(&built.bytes).unwrap();
        assert!(disk.files.is_empty());
        assert_eq!(disk.folders.len(), 1);
        assert_eq!(disk.folders[0].full_name(), "AUTO");
        assert_eq!(disk.folders[0].files[0].data, plain());

        let two = build(&plain(), None, Sides::Two).unwrap();
        assert_eq!(two.bytes.len(), 720 * 1024);
        assert_eq!(two.files, built.files);
    }

    #[test]
    fn the_boot_sector_never_runs() {
        let bytes = build(&plain(), None, Sides::One).unwrap().bytes;
        assert_ne!(words_total(&bytes[..512]), EXECUTABLE);
        let mut sector = [0; 512];
        sector[..2].copy_from_slice(&EXECUTABLE.to_be_bytes());
        never_run(&mut sector);
        assert_eq!(words_total(&sector), EXECUTABLE + 1);
        never_run(&mut sector);
        assert_eq!(words_total(&sector), EXECUTABLE + 1);
    }

    #[test]
    fn the_serial_number_follows_the_contents() {
        let first = build(&plain(), None, Sides::One).unwrap().bytes;
        assert_eq!(first, build(&plain(), None, Sides::One).unwrap().bytes);
        let other = build(&program(&[0x4e, 0x75], &[0; 4]), None, Sides::One).unwrap();
        assert_ne!(first[8..11], other.bytes[8..11]);
    }

    #[test]
    fn a_picture_runs_first() {
        for (mode, expected) in [(0, 0), (1, 1)] {
            let built = build(&plain(), Some(&picture(mode)), Sides::One).unwrap();
            assert_eq!(built.files[0], ("AUTO/TITLE.PRG".to_owned(), 32_144));
            assert_eq!(built.files[1].0, "AUTO/GAME.PRG");
            let title = &Disk::read(&built.bytes).unwrap().folders[0].files[0].data;
            assert!(check_program(title).is_ok());
            assert_eq!(title[HEADER + MODE], expected);
            assert_eq!(title[HEADER + 80 + 2..HEADER + 80 + 4], [0, 0x11]);
            assert_eq!(title[HEADER + 112..HEADER + 112 + 32_000], [0x5a; 32_000]);
        }
        let mut neo = vec![0; neochrome::FILE_LEN];
        neo[4..6].copy_from_slice(&[0x07, 0x77]);
        let title = title_program(&neo).unwrap();
        assert_eq!(title[HEADER + 80..HEADER + 82], [0x07, 0x77]);

        let refused = build(&plain(), Some(&picture(2)), Sides::One).unwrap_err();
        assert!(refused.message.contains("monochrome"), "{refused}");
        assert!(build(&plain(), Some(&[1, 2, 3]), Sides::One).is_err());
    }

    #[test]
    fn a_program_tos_could_not_load_is_refused() {
        // Fixed up at 2 and 262, by way of a step of 254 and 6.
        let text = vec![0; 266];
        assert!(check_program(&program(&text, &[0, 0, 0, 2, 1, 6, 0])).is_ok());
        for (bad, why) in [
            (vec![], "isn't"),
            (vec![0x4e; 100], "isn't"),
            (program(&text, &[0, 0, 0, 2, 1, 6]), "cut short"),
            (program(&text, &[0, 0, 0, 2, 1, 8, 0]), "damaged"),
            (program(&text, &[0, 0, 0, 3, 0]), "damaged"),
            (program(&text, &[0, 0]), "cut short"),
            (program(&[], &[0; 4]), "empty"),
            (plain()[..30].to_vec(), "cut short"),
        ] {
            let refused = check_program(&bad).unwrap_err().message;
            assert!(refused.contains(why), "{why}: {refused}");
        }
        let mut huge = plain();
        huge[2..6].fill(0xff);
        assert!(check_program(&huge).is_err());
        // Marked as needing no fixing up, so its table can be missing.
        let mut fixed = program(&text, &[]);
        fixed[27] = 1;
        assert!(check_program(&fixed).is_ok());
    }

    #[test]
    fn a_program_too_big_for_one_side_may_fit_on_two() {
        let big = program(&vec![0; 400_000], &[0; 4]);
        let refused = build(&big, None, Sides::One).unwrap_err().message;
        assert!(refused.contains("--sides 2"), "{refused}");
        assert!(build(&big, None, Sides::Two).is_ok());
        assert!(build(&program(&vec![0; 800_000], &[0; 4]), None, Sides::Two).is_err());
    }
}
