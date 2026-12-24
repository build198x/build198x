//! Master a C64 cartridge that starts at power-on (`build198x crt`).
//!
//! A cartridge starts by itself when `$8000` holds two addresses and the
//! letters `CBM80` (*Commodore 64 Programmer's Reference Guide*, 1983). A
//! program that already begins that way goes on as it is. Any other gets
//! [`STARTUP`] in front of it, which sets the machine up as the KERNAL does
//! at power-on and then starts the program.
//!
//! The `.crt` layout belongs to `format198x-commodore-c64-crt`.

use crate::basic::Error;
use format198x_commodore_c64_crt::{CrtCartridge, CrtChip, encode};

/// Where a cartridge's ROM starts.
pub const ROM_START: u16 = 0x8000;
/// The lowest address a program without its own header can load at.
pub const PROGRAM_START: u16 = 0x8020;
/// One past the end of an 8K cartridge.
const END_8K: u32 = 0xa000;
/// One past the end of a 16K cartridge.
const END_16K: u32 = 0xc000;
/// The most characters a `.crt` holds for the name.
pub const NAME_LENGTH: usize = 32;

/// `CBM80` in PETSCII, with bit 7 set in the letters.
const SIGNATURE: [u8; 5] = [0xc3, 0xc2, 0xcd, b'8', b'0'];
/// Where it is in the ROM.
const SIGNATURE_AT: usize = 4;

/// The header, and a start-up that does what the KERNAL's own reset does.
/// The program's entry goes in the last two bytes.
const STARTUP: [u8; 30] = [
    0x09, 0x80, // cold start: $8009
    0xbc, 0xfe, // RESTORE: the KERNAL's return from interrupt, so it does nothing
    0xc3, 0xc2, 0xcd, b'8', b'0', // CBM80
    0xa2, 0x00, 0x8e, 0x16, 0xd0, // LDX #0; STX $D016
    0x20, 0x84, 0xff, // JSR IOINIT
    0x20, 0x87, 0xff, // JSR RAMTAS
    0x20, 0x8a, 0xff, // JSR RESTOR
    0x20, 0x81, 0xff, // JSR CINT
    0x58, // CLI
    0x4c, 0, 0, // JMP entry
];

/// A mastered cartridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// The `.crt` bytes.
    pub bytes: Vec<u8>,
    /// The ROM's size: 8192 or 16384 bytes.
    pub rom_size: usize,
    /// Where the program starts. `None` if its own header says.
    pub entry: Option<u16>,
}

/// Compose the cartridge, in the smaller of the two sizes that holds it.
///
/// # Errors
/// Refuses a program outside the ROM, one at `$8000` without a header, an
/// entry outside the program or given for one with a header, and a name the
/// `.crt` can't hold.
pub fn build(
    code: &[u8],
    load_address: u16,
    entry: Option<u16>,
    name: &str,
) -> Result<Built, Error> {
    if code.is_empty() {
        return Err(Error::input(0, "the CODE is empty"));
    }
    let load = u32::from(load_address);
    let end = load.saturating_add(u32::try_from(code.len()).unwrap_or(u32::MAX));
    if load < u32::from(ROM_START) || end > END_16K {
        return Err(Error::build(format!(
            "{} bytes of CODE at {load} end at {}; a cartridge's program must lie within {ROM_START}–{}",
            code.len(),
            end - 1,
            END_16K - 1
        )));
    }
    if name.len() > NAME_LENGTH
        || name.trim() != name
        || !name.bytes().all(|b| (b' '..=b'~').contains(&b))
    {
        return Err(Error::argument(format!(
            "cartridge name `{name}` must be up to {NAME_LENGTH} plain ASCII characters"
        )));
    }
    let own_header = load_address == ROM_START
        && code
            .get(SIGNATURE_AT..)
            .is_some_and(|c| c.starts_with(&SIGNATURE));
    let rom_size = (if end > END_8K { END_16K } else { END_8K }) - u32::from(ROM_START);
    // An erased ROM reads as $FF.
    let mut rom = vec![0xff; rom_size as usize];
    let at = usize::from(load_address - ROM_START);
    rom[at..at + code.len()].copy_from_slice(code);
    let entry = if own_header {
        if entry.is_some() {
            return Err(Error::argument(
                "the CODE has its own cartridge header, which says where it starts; leave out --entry",
            ));
        }
        None
    } else {
        if load_address < PROGRAM_START {
            return Err(Error::build(format!(
                "CODE at {load} has no CBM80 header at {ROM_START}; add one, or load at {PROGRAM_START} or above and leave the header to this tool"
            )));
        }
        let entry = entry.unwrap_or(load_address);
        if u32::from(entry) < load || u32::from(entry) >= end {
            return Err(Error::argument(format!(
                "entry {entry} is outside the CODE, which occupies {load}–{}",
                end - 1
            )));
        }
        rom[..STARTUP.len()].copy_from_slice(&STARTUP);
        rom[STARTUP.len() - 2..STARTUP.len()].copy_from_slice(&entry.to_le_bytes());
        Some(entry)
    };
    let cartridge = CrtCartridge {
        hardware_type: 0,
        exrom: true,
        game: end > END_8K,
        name: name.to_owned(),
        chips: vec![CrtChip {
            chip_type: 0,
            bank: 0,
            load_address: ROM_START,
            data: rom,
        }],
    };
    Ok(Built {
        bytes: encode(&cartridge).map_err(|e| Error::build(e.to_string()))?,
        rom_size: rom_size as usize,
        entry,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use format198x_commodore_c64_crt::{CrtMode, parse};

    fn rom(built: &Built) -> Vec<u8> {
        parse(&built.bytes).unwrap().chips.remove(0).data
    }

    #[test]
    fn a_plain_program_gets_a_header_and_start_up() {
        let built = build(&[0xea, 0x60], PROGRAM_START, Some(0x8021), "GAME").unwrap();
        let cartridge = parse(&built.bytes).unwrap();
        assert_eq!(
            (cartridge.mode(), &cartridge.name[..]),
            (CrtMode::Rom8k, "GAME")
        );
        assert_eq!((built.rom_size, built.entry), (0x2000, Some(0x8021)));
        let rom = rom(&built);
        assert_eq!(rom[SIGNATURE_AT..SIGNATURE_AT + 5], SIGNATURE);
        assert_eq!(rom[27..30], [0x4c, 0x21, 0x80]);
        assert_eq!(rom[0x1e..0x23], [0xff, 0xff, 0xea, 0x60, 0xff]);
    }

    #[test]
    fn a_program_with_its_own_header_is_left_alone() {
        let mut code = STARTUP.to_vec();
        code[2] = 0x55;
        let built = build(&code, ROM_START, None, "").unwrap();
        assert!(rom(&built).starts_with(&code));
        assert_eq!(built.entry, None);
        assert!(build(&code, ROM_START, Some(0x8009), "").is_err());
        assert!(build(&[0; 9], ROM_START, None, "").is_err(), "no header");
        assert!(build(&[0; 9], 0x801f, None, "").is_err(), "no room for one");
    }

    #[test]
    fn the_rom_is_as_big_as_it_needs_to_be() {
        let all = vec![0x60; 0x4000 - 0x20];
        for (length, size, mode) in [
            (0x2000 - 0x20, 0x2000, CrtMode::Rom8k),
            (0x2000 - 0x1f, 0x4000, CrtMode::Rom16k),
            (0x4000 - 0x20, 0x4000, CrtMode::Rom16k),
        ] {
            let built = build(&all[..length], PROGRAM_START, None, "").unwrap();
            assert_eq!(built.rom_size, size);
            assert_eq!(parse(&built.bytes).unwrap().mode(), mode);
        }
        assert!(build(&all, PROGRAM_START + 1, None, "").is_err());
        assert!(build(&[0x60], 0x7fff, None, "").is_err());
        assert!(build(&[], PROGRAM_START, None, "").is_err());
        assert!(build(&[0x60], 0xbfff, Some(0xc000), "").is_err());
    }

    #[test]
    fn names_must_fit_the_header() {
        let named = |name: &str| build(&[0x60], PROGRAM_START, None, name).is_ok();
        assert!(named(&"X".repeat(32)));
        assert!(!named(&"X".repeat(33)));
        assert!(!named("GAME "));
        assert!(!named("\u{e9}"));
    }
}
