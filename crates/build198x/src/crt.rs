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
//!
//! [`build_msx`] and [`build_msx_basic`] make the ROM of an MSX cartridge, which
//! starts with the letters `AB` and the addresses BASIC should start from (*The
//! MSX Technical Data Book*, 1984).

use crate::basic::{Error, Machine, lint};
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

/// Where an MSX cartridge's ROM starts, when it holds machine code.
pub const MSX_ROM_START: u16 = 0x4000;
/// The lowest address an MSX program without its own header can load at.
pub const MSX_PROGRAM_START: u16 = 0x4040;
/// One past the end of a 16K cartridge, where the second half of a 32K one starts.
const MSX_END_16K: u32 = 0x8000;
const MSX_END_32K: u32 = 0xc000;
const MSX_SIGNATURE: [u8; 2] = *b"AB";
/// The header is 16 bytes: the signature, then the addresses of start-up code,
/// two kinds of BASIC extension, and a stored BASIC program. Zero means none.
const MSX_HEADER_LENGTH: usize = 16;
/// The start-up code goes straight after the header.
const MSX_INIT: u16 = MSX_ROM_START + MSX_HEADER_LENGTH as u16;

/// The start-up for a 32K cartridge. The MSX has switched in only the half at
/// `$4000`, so this finds which slot that is in and switches in the rest, as the
/// Data Book shows. A jump to the program follows.
const MSX_SECOND_HALF: [u8; 33] = [
    0xcd, 0x38, 0x01, // CALL RSLREG: the slot in each quarter of memory
    0x0f, 0x0f, 0xe6, 0x03, // RRCA; RRCA; AND 3: the one at $4000
    0x4f, 0x06, 0x00, // LD C,A; LD B,0
    0x21, 0xc1, 0xfc, // LD HL,EXPTBL
    0x09, 0xb6, // ADD HL,BC; OR (HL): is the slot expanded?
    0xf2, 0x2b, 0x40, // JP P,$402B: no
    0x4f, 0x23, 0x23, 0x23, 0x23, // LD C,A; INC HL four times: to SLTTBL
    0x7e, 0xe6, 0x0c, 0xb1, // LD A,(HL); AND 12; OR C: which part of it
    0x26, 0x80, 0xcd, 0x24, 0x00, // $402B: LD H,$80; CALL ENASLT
    0xfb, // EI
];

/// Make the ROM of an MSX cartridge, 16K or 32K, whichever holds the program.
///
/// # Errors
/// Refuses a program outside the ROM, one below [`MSX_PROGRAM_START`] without a
/// header, and an entry outside the program or given for one with a header.
pub fn build_msx(code: &[u8], load_address: u16, entry: Option<u16>) -> Result<Built, Error> {
    if code.is_empty() {
        return Err(Error::input(0, "the CODE is empty"));
    }
    let load = u32::from(load_address);
    let end = load.saturating_add(u32::try_from(code.len()).unwrap_or(u32::MAX));
    if load < u32::from(MSX_ROM_START) || end > MSX_END_32K {
        return Err(Error::build(format!(
            "{} bytes of CODE at {load} end at {}; an MSX cartridge's program must lie within {MSX_ROM_START}–{}",
            code.len(),
            end - 1,
            MSX_END_32K - 1
        )));
    }
    let own_header = load_address == MSX_ROM_START && code.starts_with(&MSX_SIGNATURE);
    let two_halves = end > MSX_END_16K;
    let rom_size = if two_halves { 0x8000 } else { 0x4000 };
    let mut rom = vec![0xff; rom_size];
    let at = usize::from(load_address - MSX_ROM_START);
    rom[at..at + code.len()].copy_from_slice(code);
    let entry = start(
        own_header,
        (load_address, end),
        entry,
        MSX_PROGRAM_START,
        "AB",
    )?;
    if let Some(entry) = entry {
        let mut startup = msx_header(MSX_INIT, 0);
        if two_halves {
            startup.extend(MSX_SECOND_HALF);
        }
        startup.push(0xc3); // JP
        startup.extend(entry.to_le_bytes());
        rom[..startup.len()].copy_from_slice(&startup);
    }
    Ok(Built {
        bytes: rom,
        rom_size,
        entry,
    })
}

/// Make the ROM of an MSX cartridge that runs a BASIC listing.
///
/// BASIC runs from the half at `$8000`. A bare 16K ROM can't say that is where it
/// goes, so this is a 32K one. Its first half has only a header with nothing to
/// start, which tells an emulator that the ROM begins at `$4000`.
///
/// # Errors
/// Refuses a listing that fails lint or doesn't fit.
pub fn build_msx_basic(source: &str) -> Result<Built, Error> {
    /// BASIC in a cartridge starts here, and a stored program needs a zero first.
    const ROM: usize = 0x8000;
    const TEXT: usize = ROM + MSX_HEADER_LENGTH;
    /// Where the tokeniser places a program: BASIC's usual place in RAM.
    const RAM: usize = 0x8001;

    if let Some(first) = lint::check(Machine::MicrosoftMsx1, source)?.first() {
        return Err(Error::input(first.line, first.message.clone()));
    }
    let mut program = format198x_microsoft_msx_bas::tokenise(source)?.bytes;
    if source.lines().all(|line| line.trim().is_empty()) {
        return Err(Error::input(0, "Enter at least one numbered BASIC line"));
    }
    let mut rom = vec![0xff; 0x8000];
    let half = ROM - usize::from(MSX_ROM_START);
    let room = rom.len() - half - MSX_HEADER_LENGTH - 1;
    if program.len() > room {
        return Err(Error::build(format!(
            "the BASIC program is {} bytes; an MSX cartridge has room for {room}",
            program.len()
        )));
    }
    // Each line starts with the address of the next, and the last with zero.
    let mut line = 0;
    loop {
        let next = usize::from(u16::from_le_bytes([program[line], program[line + 1]]));
        if next == 0 {
            break;
        }
        let moved = (next - RAM + TEXT + 1) as u16;
        program[line..line + 2].copy_from_slice(&moved.to_le_bytes());
        line = next - RAM;
    }
    rom[..MSX_HEADER_LENGTH].copy_from_slice(&msx_header(0, 0));
    let mut start = msx_header(0, TEXT as u16);
    start.push(0);
    start.extend(program);
    rom[half..half + start.len()].copy_from_slice(&start);
    Ok(Built {
        rom_size: rom.len(),
        bytes: rom,
        entry: None,
    })
}

fn msx_header(init: u16, text: u16) -> Vec<u8> {
    let mut header = MSX_SIGNATURE.to_vec();
    for address in [init, 0, 0, text] {
        header.extend(address.to_le_bytes());
    }
    header.resize(MSX_HEADER_LENGTH, 0);
    header
}

/// Where a Master System cartridge's header is, in every size this makes.
const SEGA_HEADER: std::ops::Range<usize> = 0x7ff0..0x8000;
const SEGA_SIGNATURE: [u8; 8] = *b"TMR SEGA";
/// The checksum is here, low byte first.
const SEGA_CHECKSUM: usize = 0x7ffa;
/// The top half of this byte is the region, and the bottom half the size.
const SEGA_REGION_AND_SIZE: usize = 0x7fff;
/// The region of consoles sold outside Japan, which are the ones that check it.
const SEGA_EXPORT: u8 = 0x40;
/// The sizes this makes, with the header's code for each. Sega's manual stops
/// at 256K. Released 512K games say 256K, which has the console sum that much.
const SEGA_SIZES: [(usize, u8, usize); 5] = [
    (0x8000, 0xc, 0x8000),
    (0x1_0000, 0xe, 0x1_0000),
    (0x2_0000, 0xf, 0x2_0000),
    (0x4_0000, 0, 0x4_0000),
    (0x8_0000, 0, 0x4_0000),
];

/// Make the ROM of a Master System cartridge, in the smallest size that holds
/// the program, with the header a console's start-up ROM looks for.
///
/// The console starts every program at address 0, so `code` is the ROM from
/// there. A header it already has keeps its product code and version, and gets
/// the right checksum, region and size.
///
/// # Errors
/// Refuses an empty program, one over 512K, and one with anything but a header
/// or blank bytes at `$7FF0`–`$7FFF`.
pub fn build_sega_master_system(code: &[u8]) -> Result<Built, Error> {
    if code.is_empty() {
        return Err(Error::input(0, "the CODE is empty"));
    }
    let Some((rom_size, size, summed)) =
        (SEGA_SIZES.into_iter()).find(|(bytes, ..)| code.len() <= *bytes)
    else {
        return Err(Error::build(format!(
            "the CODE is {} bytes; a Master System cartridge holds up to 524288",
            code.len()
        )));
    };
    let mut rom = code.to_vec();
    rom.resize(rom_size, 0xff);
    let header = &mut rom[SEGA_HEADER];
    if !header.starts_with(&SEGA_SIGNATURE) {
        if !(header.iter().all(|b| *b == 0) || header.iter().all(|b| *b == 0xff)) {
            return Err(Error::build(
                "the CODE uses 32752-32767 ($7FF0-$7FFF), where the cartridge's header goes; leave those 16 bytes blank",
            ));
        }
        header.fill(0);
        header[..SEGA_SIGNATURE.len()].copy_from_slice(&SEGA_SIGNATURE);
    }
    rom[SEGA_REGION_AND_SIZE] = SEGA_EXPORT | size;
    // The header isn't in the sum.
    let checksum = (rom[..SEGA_HEADER.start].iter())
        .chain(&rom[SEGA_HEADER.end..summed])
        .fold(0_u16, |sum, byte| sum.wrapping_add(u16::from(*byte)));
    rom[SEGA_CHECKSUM..SEGA_CHECKSUM + 2].copy_from_slice(&checksum.to_le_bytes());
    Ok(Built {
        bytes: rom,
        rom_size,
        entry: Some(0),
    })
}

/// The Mega Drive's header, which the program supplies.
const MEGA_DRIVE_HEADER: std::ops::Range<usize> = 0x100..0x200;
const MEGA_DRIVE_CHECKSUM: usize = 0x18e;
const MEGA_DRIVE_ROM_START: usize = 0x1a0;
const MEGA_DRIVE_ROM_END: usize = 0x1a4;
/// 128K, the smallest size this makes.
const MEGA_DRIVE_SMALLEST: usize = 0x2_0000;
/// The largest ROM the 68000 sees without extra hardware in the cartridge.
const MEGA_DRIVE_LARGEST: usize = 0x40_0000;

/// Master a Mega Drive cartridge: pad `code` to a size ROMs come in, then
/// write the ROM's addresses and checksum into the header it already has.
///
/// `code` is the ROM from address 0, starting with the 68000's vectors. The
/// title and other details in the header stay as they are.
///
/// # Errors
/// `code` has no header, or doesn't fit in 4 MB.
pub fn build_sega_mega_drive(code: &[u8]) -> Result<Built, Error> {
    if code.is_empty() {
        return Err(Error::input(0, "the CODE is empty"));
    }
    if code.len() > MEGA_DRIVE_LARGEST {
        return Err(Error::build(format!(
            "the CODE is {} bytes; a Mega Drive cartridge holds up to {MEGA_DRIVE_LARGEST}",
            code.len()
        )));
    }
    // Consoles with a start-up ROM check for SEGA here before starting a game.
    let header = code.get(MEGA_DRIVE_HEADER);
    if !header.is_some_and(|header| header.starts_with(b"SEGA")) {
        return Err(Error::build(
            "the CODE has no header; put one at 256-511 ($100-$1FF), starting with \"SEGA MEGA DRIVE \" or \"SEGA GENESIS    \"",
        ));
    }
    let rom_size = code.len().next_power_of_two().max(MEGA_DRIVE_SMALLEST);
    let mut rom = code.to_vec();
    rom.resize(rom_size, 0xff);
    rom[MEGA_DRIVE_ROM_START..MEGA_DRIVE_ROM_END].fill(0);
    let end = u32::try_from(rom_size - 1).expect("at most 4 MB");
    rom[MEGA_DRIVE_ROM_END..MEGA_DRIVE_ROM_END + 4].copy_from_slice(&end.to_be_bytes());
    // Every word after the header.
    let checksum = rom[MEGA_DRIVE_HEADER.end..]
        .as_chunks::<2>()
        .0
        .iter()
        .fold(0_u16, |sum, word| {
            sum.wrapping_add(u16::from_be_bytes(*word))
        });
    rom[MEGA_DRIVE_CHECKSUM..MEGA_DRIVE_CHECKSUM + 2].copy_from_slice(&checksum.to_be_bytes());
    Ok(Built {
        bytes: rom,
        rom_size,
        entry: None,
    })
}

#[cfg(test)]
mod mega_drive_tests {
    use super::*;

    fn program(length: usize) -> Vec<u8> {
        let mut code = vec![1; length];
        code[0x100..0x200].fill(b' ');
        code[0x100..0x110].copy_from_slice(b"SEGA MEGA DRIVE ");
        code[0x150..0x154].copy_from_slice(b"GAME");
        code
    }

    #[test]
    fn the_header_gets_the_roms_end_and_checksum() {
        let code = program(0x204);
        let rom = build_sega_mega_drive(&code).expect("build").bytes;
        assert_eq!(rom.len(), MEGA_DRIVE_SMALLEST);
        assert_eq!(rom[0x1a0..0x1a8], [0, 0, 0, 0, 0, 1, 0xff, 0xff]);
        // Two words of $0101, then $FFFF to the end.
        let blank = u32::try_from((rom.len() - 0x204) / 2).expect("small");
        let sum = (0x202 + blank * 0xffff) & 0xffff;
        assert_eq!(u32::from(u16::from_be_bytes([rom[0x18e], rom[0x18f]])), sum);
        // Everything else is the program's own.
        let mut same = rom[..0x204].to_vec();
        same[0x18e..0x190].fill(b' ');
        same[0x1a0..0x1a8].fill(b' ');
        assert_eq!(same, code);
        assert!(rom[0x204..].iter().all(|b| *b == 0xff));
    }

    #[test]
    fn finishing_a_finished_rom_changes_nothing() {
        let once = build_sega_mega_drive(&program(0x3_0001)).expect("build");
        assert_eq!(once.rom_size, 0x4_0000);
        assert_eq!(build_sega_mega_drive(&once.bytes).expect("again"), once);
    }

    #[test]
    fn a_program_that_cannot_be_a_cartridge_is_refused() {
        for code in [vec![], vec![0; 0x100], vec![0; 0x400], program(0x40_0001)] {
            assert!(build_sega_mega_drive(&code).is_err(), "{}", code.len());
        }
        assert!(build_sega_mega_drive(&program(0x40_0000)).is_ok());
    }
}

#[cfg(test)]
mod sega_tests {
    use super::*;

    fn checksum(rom: &[u8]) -> u16 {
        u16::from_le_bytes([rom[0x7ffa], rom[0x7ffb]])
    }

    #[test]
    fn a_small_program_gets_a_32k_rom_and_a_header() {
        let built = build_sega_master_system(&[0xf3, 0x76]).expect("build");
        assert_eq!(built.rom_size, 0x8000);
        assert_eq!(built.bytes.len(), 0x8000);
        assert_eq!(&built.bytes[..3], [0xf3, 0x76, 0xff]);
        assert_eq!(&built.bytes[0x7ff0..0x7ffa], b"TMR SEGA\0\0");
        assert_eq!(&built.bytes[0x7ffc..], [0, 0, 0, 0x4c]);
        let sum = 0xf3 + 0x76 + (0x7ff0 - 2) * 0xff_u32;
        assert_eq!(u32::from(checksum(&built.bytes)), sum & 0xffff);
    }

    #[test]
    fn larger_programs_say_their_size_and_sum_what_the_console_sums() {
        for (length, size, code, summed) in [
            (0x8001, 0x1_0000, 0x4e, 0x1_0000),
            (0x1_0001, 0x2_0000, 0x4f, 0x2_0000),
            (0x2_0001, 0x4_0000, 0x40, 0x4_0000),
            (0x8_0000, 0x8_0000, 0x40, 0x4_0000_u32),
        ] {
            let mut program = vec![1; length];
            program[0x7ff0..0x8000].fill(0);
            program.resize(size, 1);
            let built = build_sega_master_system(&program[..length]).expect("build");
            assert_eq!(built.rom_size, size);
            assert_eq!(built.bytes[0x7fff], code);
            let blank = u32::try_from(size - length).expect("size").min(summed);
            let sum = summed - 16 + blank * 0xfe;
            assert_eq!(u32::from(checksum(&built.bytes)), sum & 0xffff, "{length}");
        }
        assert!(build_sega_master_system(&vec![0; 0x8_0001]).is_err());
        assert!(build_sega_master_system(&[]).is_err());
    }

    #[test]
    fn its_own_header_keeps_the_product_code_and_other_bytes_are_refused() {
        let mut program = vec![2; 0x8000];
        let refused = build_sega_master_system(&program).expect_err("code in the way");
        assert!(refused.message.contains("$7FF0"), "{}", refused.message);
        program[0x7ff0..0x8000].copy_from_slice(b"TMR SEGA  \x01\x02\x34\x12\x05\x4b");
        let built = build_sega_master_system(&program).expect("build");
        assert_eq!(&built.bytes[0x7ff8..0x7ffa], b"  ");
        assert_eq!(checksum(&built.bytes), 0xffe0);
        assert_eq!(&built.bytes[0x7ffc..], [0x34, 0x12, 0x05, 0x4c]);
    }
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

    #[test]
    fn an_msx_program_gets_a_header_and_a_jump() {
        let built = build_msx(&[0xf3, 0x76], 0x4040, Some(0x4041)).unwrap();
        assert_eq!(built.bytes.len(), 0x4000);
        assert_eq!(built.bytes[..4], [b'A', b'B', 0x10, 0x40]);
        assert_eq!(built.bytes[4..16], [0; 12]);
        assert_eq!(built.bytes[16..19], [0xc3, 0x41, 0x40]);
        assert_eq!(built.bytes[0x40..0x43], [0xf3, 0x76, 0xff]);
        assert_eq!(
            build_msx(&[0; 0x3fc0], 0x4040, None).unwrap().rom_size,
            0x4000
        );

        let built = build_msx(&[0; 0x3fc1], 0x4040, None).unwrap();
        assert_eq!(built.rom_size, 0x8000);
        assert_eq!(built.bytes[16..49], MSX_SECOND_HALF);
        // The jump inside it skips to `LD H,$80`.
        assert_eq!(built.bytes[0x2b..0x2d], [0x26, 0x80]);
        assert_eq!(built.bytes[49..52], [0xc3, 0x40, 0x40]);
    }

    #[test]
    fn an_msx_program_can_bring_its_own_header() {
        let mut code = b"AB".to_vec();
        code.extend([0x10, 0x40, 0, 0, 0, 0, 0, 0]);
        let built = build_msx(&code, 0x4000, None).unwrap();
        assert_eq!(built.bytes[..code.len()], code);
        assert_eq!(built.entry, None);
        assert!(build_msx(&code, 0x4000, Some(0x4000)).is_err());
        assert!(build_msx(&[0], 0x4000, None).is_err());
        assert!(build_msx(&[0], 0x403f, None).is_err());
        assert!(build_msx(&[0; 2], 0xbfff, None).is_err());
        assert!(build_msx(&[], 0x4040, None).is_err());
    }

    #[test]
    fn msx_basic_runs_where_it_lies() {
        let built = build_msx_basic("10 PRINT\n20 GOTO 10\n").unwrap();
        let (first, rom) = built.bytes.split_at(0x4000);
        assert_eq!(first[..16], *b"AB\0\0\0\0\0\0\0\0\0\0\0\0\0\0");
        assert!(first[16..].iter().all(|b| *b == 0xff));
        assert_eq!(rom.len(), 0x4000);
        assert_eq!(rom[..10], [b'A', b'B', 0, 0, 0, 0, 0, 0, 0x10, 0x80]);
        assert_eq!(rom[16], 0);
        // Line 10 is at $8011 and points to line 20, which points to the end.
        assert_eq!(rom[0x11..0x17], [0x17, 0x80, 10, 0, 0x91, 0]);
        assert_eq!(rom[0x17..0x1b], [0x21, 0x80, 20, 0]);
        assert_eq!(rom[0x21..0x24], [0, 0, 0xff]);
        assert_eq!(build_msx_basic("PRINT\n").unwrap_err().line, 1);
        assert!(build_msx_basic("\n").is_err());
        let long: String = (1..=80)
            .map(|n| format!("{n} REM {}\n", "A".repeat(220)))
            .collect();
        let refused = build_msx_basic(&long).unwrap_err().message;
        assert!(refused.contains("room for 16367"), "{refused}");
    }
}
