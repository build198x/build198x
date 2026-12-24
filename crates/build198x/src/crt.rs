//! Master a C64 cartridge that starts at power-on (`build198x crt`).
//!
//! A cartridge starts by itself when `$8000` holds two addresses and the
//! letters `CBM80` (*Commodore 64 Programmer's Reference Guide*, 1983). A
//! program that already begins that way goes on as it is. Any other gets
//! [`STARTUP`] in front of it, which sets the machine up as the KERNAL does
//! at power-on and then starts the program.
//!
//! The `.crt` layout belongs to `format198x-commodore-c64-crt`.
//!
//! [`build_vic_20`] does the same for the VIC-20, whose cartridge starts at
//! `$A000` and says `A0CBM` (*COMPUTE!'s Mapping the VIC*, 1984). Its `.crt` is
//! `format198x-commodore-vic-20-crt`'s.

use crate::basic::Error;
use format198x_commodore_c64_crt::{CrtCartridge, CrtChip, encode};
use format198x_commodore_vic_20_crt as vic_crt;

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

fn check_name(name: &str) -> Result<(), Error> {
    if name.len() > NAME_LENGTH
        || name.trim() != name
        || !name.bytes().all(|b| (b' '..=b'~').contains(&b))
    {
        return Err(Error::argument(format!(
            "cartridge name `{name}` must be up to {NAME_LENGTH} plain ASCII characters"
        )));
    }
    Ok(())
}

/// Where the program starts, or `None` if its own header says. `end` is one
/// past the program, and `lowest` leaves room for this tool's header.
fn start(
    own_header: bool,
    (load_address, end): (u16, u32),
    entry: Option<u16>,
    lowest: u16,
    signature: &str,
) -> Result<Option<u16>, Error> {
    if own_header {
        return match entry {
            None => Ok(None),
            Some(_) => Err(Error::argument(
                "the CODE has its own cartridge header, which says where it starts; leave out --entry",
            )),
        };
    }
    if load_address < lowest {
        return Err(Error::build(format!(
            "CODE at {load_address} has no {signature} header at {}; add one, or load at {lowest} or above and leave the header to this tool",
            lowest & 0xff00
        )));
    }
    let entry = entry.unwrap_or(load_address);
    if entry < load_address || u32::from(entry) >= end {
        return Err(Error::argument(format!(
            "entry {entry} is outside the CODE, which occupies {load_address}–{}",
            end - 1
        )));
    }
    Ok(Some(entry))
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
    check_name(name)?;
    let own_header = load_address == ROM_START
        && code
            .get(SIGNATURE_AT..)
            .is_some_and(|c| c.starts_with(&SIGNATURE));
    let rom_size = (if end > END_8K { END_16K } else { END_8K }) - u32::from(ROM_START);
    // An erased ROM reads as $FF.
    let mut rom = vec![0xff; rom_size as usize];
    let at = usize::from(load_address - ROM_START);
    rom[at..at + code.len()].copy_from_slice(code);
    let entry = start(
        own_header,
        (load_address, end),
        entry,
        PROGRAM_START,
        "CBM80",
    )?;
    if let Some(entry) = entry {
        rom[..STARTUP.len()].copy_from_slice(&STARTUP);
        rom[STARTUP.len() - 2..STARTUP.len()].copy_from_slice(&entry.to_le_bytes());
    }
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

/// Where a VIC-20 cartridge's ROM starts.
pub const VIC_20_ROM_START: u16 = 0xa000;
/// The lowest address a VIC-20 program without its own header can load at.
pub const VIC_20_PROGRAM_START: u16 = 0xa020;
const VIC_20_END: u32 = 0xc000;
/// `A0CBM` in PETSCII, with bit 7 set in the last three letters.
const VIC_20_SIGNATURE: [u8; 5] = [b'A', b'0', 0xc3, 0xc2, 0xcd];
/// Where the program's entry goes in [`VIC_20_STARTUP`].
const VIC_20_ENTRY_AT: usize = 23;

/// The VIC-20's header and start-up. RESTORE is acknowledged and otherwise
/// does nothing.
const VIC_20_STARTUP: [u8; 31] = [
    0x09, 0xa0, // cold start: $A009
    0x19, 0xa0, // RESTORE: $A019
    b'A', b'0', 0xc3, 0xc2, 0xcd, // A0CBM
    0x20, 0x8d, 0xfd, // JSR INITMEM
    0x20, 0x52, 0xfd, // JSR RESTOR
    0x20, 0xf9, 0xfd, // JSR INITVIA
    0x20, 0x18, 0xe5, // JSR INITSK
    0x58, // CLI
    0x4c, 0, 0, // JMP entry
    0x2c, 0x11, 0x91, // BIT $9111, which clears the VIA's RESTORE flag
    0x4c, 0x56, 0xff, // JMP to the KERNAL's return from interrupt
];

/// How a VIC-20 cartridge is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VicFormat {
    /// VICE's `.crt`, which holds the address and a name.
    Crt,
    /// The ROM and nothing else, as `.a0` files and EPROMs hold it.
    Rom,
}

/// Compose an 8K VIC-20 cartridge.
///
/// # Errors
/// Refuses what [`build`] does, for the ROM at `$A000`–`$BFFF`. A name is
/// checked only for a `.crt`, because a ROM has nowhere to put one.
pub fn build_vic_20(
    code: &[u8],
    load_address: u16,
    entry: Option<u16>,
    name: &str,
    format: VicFormat,
) -> Result<Built, Error> {
    if code.is_empty() {
        return Err(Error::input(0, "the CODE is empty"));
    }
    let load = u32::from(load_address);
    let end = load.saturating_add(u32::try_from(code.len()).unwrap_or(u32::MAX));
    if load < u32::from(VIC_20_ROM_START) || end > VIC_20_END {
        return Err(Error::build(format!(
            "{} bytes of CODE at {load} end at {}; a VIC-20 cartridge's program must lie within {VIC_20_ROM_START}–{}",
            code.len(),
            end - 1,
            VIC_20_END - 1
        )));
    }
    // An erased ROM reads as $FF.
    let mut rom = vec![0xff; 0x2000];
    let at = usize::from(load_address - VIC_20_ROM_START);
    rom[at..at + code.len()].copy_from_slice(code);
    let own_header = load_address == VIC_20_ROM_START
        && code
            .get(SIGNATURE_AT..)
            .is_some_and(|c| c.starts_with(&VIC_20_SIGNATURE));
    let entry = start(
        own_header,
        (load_address, end),
        entry,
        VIC_20_PROGRAM_START,
        "A0CBM",
    )?;
    if let Some(entry) = entry {
        rom[..VIC_20_STARTUP.len()].copy_from_slice(&VIC_20_STARTUP);
        rom[VIC_20_ENTRY_AT..VIC_20_ENTRY_AT + 2].copy_from_slice(&entry.to_le_bytes());
    }
    let rom_size = rom.len();
    let bytes = match format {
        VicFormat::Rom => rom,
        VicFormat::Crt => {
            check_name(name)?;
            vic_crt::encode(&vic_crt::Cartridge {
                hardware_type: 0,
                name: name.to_owned(),
                blocks: vec![vic_crt::CartridgeBlock {
                    load_address: VIC_20_ROM_START,
                    data: rom,
                }],
            })
            .map_err(|e| Error::build(e.to_string()))?
        }
    };
    Ok(Built {
        bytes,
        rom_size,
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

    #[test]
    fn a_vic_20_program_gets_a_header_and_start_up() {
        let make = |format| build_vic_20(&[0xea, 0x60], 0xa020, Some(0xa021), "GAME", format);
        let rom = make(VicFormat::Rom).unwrap();
        assert_eq!((rom.bytes.len(), rom.entry), (0x2000, Some(0xa021)));
        assert_eq!(rom.bytes[4..9], VIC_20_SIGNATURE);
        assert_eq!(rom.bytes[22..25], [0x4c, 0x21, 0xa0]);
        assert_eq!(rom.bytes[25], 0x2c, "where RESTORE goes");
        assert_eq!(rom.bytes[31..35], [0xff, 0xea, 0x60, 0xff]);
        let crt = make(VicFormat::Crt).unwrap();
        let cartridge = vic_crt::parse(&crt.bytes).unwrap();
        assert!(cartridge.is_autostart());
        assert_eq!(cartridge.name, "GAME");
        assert_eq!(cartridge.blocks[0].load_address, 0xa000);
        assert_eq!(cartridge.blocks[0].data, rom.bytes);
    }

    #[test]
    fn a_vic_20_cartridge_refuses_what_it_cannot_hold() {
        let make = |code: &[u8], load, entry, name: &str, format| {
            build_vic_20(code, load, entry, name, format).map(|b| b.entry)
        };
        let rom = VicFormat::Rom;
        assert_eq!(make(&VIC_20_STARTUP, 0xa000, None, "", rom), Ok(None));
        assert!(make(&VIC_20_STARTUP, 0xa000, Some(0xa009), "", rom).is_err());
        assert!(make(&[0; 9], 0xa000, None, "", rom).is_err(), "no header");
        assert!(make(&[0; 9], 0xa01f, None, "", rom).is_err(), "no room");
        let all = [0x60; 0x2000 - 0x20];
        assert_eq!(make(&all, 0xa020, None, "", rom), Ok(Some(0xa020)));
        assert!(make(&all, 0xa021, None, "", rom).is_err());
        assert!(make(&[0x60], 0x9fff, None, "", rom).is_err());
        assert!(make(&[0x60], 0xa020, Some(0xa021), "", rom).is_err());
        assert!(make(&[], 0xa020, None, "", rom).is_err());
        assert!(make(&[0x60], 0xa020, None, "\u{e9}", rom).is_ok());
        assert!(make(&[0x60], 0xa020, None, "\u{e9}", VicFormat::Crt).is_err());
    }
}
