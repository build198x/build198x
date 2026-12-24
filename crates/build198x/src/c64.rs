//! What a C64 program needs in front of it to start from disk or tape.
//!
//! The first file is always a BASIC program at `$0801`, so `RUN` starts it. A
//! program that already is one goes on by itself. Anything else gets a small
//! machine-code loader, which can show a picture while the program loads.
//!
//! The loader moves its last part to `$02A7`, which the C64 leaves free, so
//! the program can load over the rest of it. The picture goes to `$E000`, the
//! RAM beneath the KERNAL, with its colours at `$CC00`.

use crate::basic::{Error, Machine, lint};
use format198x_commodore_c64_art_studio as art_studio;
use format198x_commodore_c64_bas as bas;
use format198x_commodore_c64_koala as koala;

/// Where BASIC programs start.
pub const BASIC_START: u16 = 0x0801;
/// One past the last address a program can load at: the I/O chips follow.
pub const RAM_END: u32 = 0xd000;
/// The same with a loading screen, whose colours follow.
pub const RAM_END_WITH_SCREEN: u32 = 0xcc00;
/// One past the last address a BASIC program can use, where the ROM starts.
pub const BASIC_END: u32 = 0xa000;
/// The name the loader looks for.
pub const CODE_NAME: &str = "CODE";

/// Where a machine's BASIC keeps a program, and the ROM routines that start one.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Layout {
    pub(crate) basic_start: u16,
    /// Rebuild the links between lines.
    pub(crate) relink: u16,
    /// Clear the variables and point at the first line.
    pub(crate) clear: u16,
    /// Run from there.
    pub(crate) run: u16,
}

const LAYOUT: Layout = Layout {
    basic_start: BASIC_START,
    relink: 0xa533,
    clear: 0xa659,
    run: 0xa7ae,
};

/// Free on the VIC-20 too.
const RESIDENT: u16 = 0x02a7;
const RESIDENT_END: u16 = 0x0300;
const PICTURE: u16 = 0xe000;
const PICTURE_CELLS: u16 = 0xcc00;
const COLOUR_RAM: u16 = 0xd800;

/// What the media starts.
#[derive(Debug, Clone, Copy)]
pub enum Program<'a> {
    /// An assembled program.
    Code {
        /// Its bytes, without a load address.
        code: &'a [u8],
        /// Where it loads.
        load_address: u16,
        /// Where it starts. `None` runs its own BASIC line if it loads at
        /// `$0801`, and otherwise means the load address.
        entry: Option<u16>,
    },
    /// A numbered BASIC V2 listing.
    Basic(&'a str),
}

/// A picture to show while the program loads.
#[derive(Debug, Clone, Copy)]
pub struct Screen<'a> {
    /// A Koala Painter or OCP Art Studio file.
    pub data: &'a [u8],
    /// The border's colour, 0 to 15.
    pub border: u8,
}

/// One program file: its load address and its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// Where it loads.
    pub load_address: u16,
    /// Its bytes.
    pub data: Vec<u8>,
}

/// The files to put on the media, in the order they load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    /// The file `RUN` starts.
    pub first: File,
    /// The program, when `first` is a loader that looks for [`CODE_NAME`].
    pub code: Option<File>,
}

/// Work out the files a program needs.
///
/// # Errors
/// Refuses a program outside the RAM it can load into, an entry outside the
/// program, a program at `$0801` with no entry and no BASIC line, a listing
/// that fails lint, and a picture that is neither format.
pub fn files(program: &Program<'_>, screen: Option<&Screen<'_>>) -> Result<Files, Error> {
    let (file, start) = match *program {
        Program::Basic(source) => {
            if let Some(first) = lint::check(Machine::CommodoreC64, source)?.first() {
                return Err(Error::input(first.line, first.message.clone()));
            }
            // The tokeniser's bytes start with the load address.
            let data = bas::tokenise(source)?.bytes[2..].to_vec();
            if u32::from(BASIC_START) + length(&data) > BASIC_END {
                return Err(Error::build(format!(
                    "the BASIC program is {} bytes; a C64 has room for {}",
                    data.len(),
                    BASIC_END - u32::from(BASIC_START)
                )));
            }
            let file = File {
                load_address: BASIC_START,
                data,
            };
            (file, Start::Run)
        }
        Program::Code {
            code,
            load_address,
            entry,
        } => {
            let start = check_code(code, load_address, entry, screen.is_some())?;
            let file = File {
                load_address,
                data: code.to_vec(),
            };
            (file, start)
        }
    };
    if screen.is_none() && start == Start::Run {
        return Ok(Files {
            first: file,
            code: None,
        });
    }
    let picture = screen.map(picture).transpose()?;
    Ok(Files {
        first: File {
            load_address: BASIC_START,
            data: loader(LAYOUT, start, picture.as_ref()),
        },
        code: Some(file),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Start {
    /// `RUN` the BASIC program that was loaded.
    Run,
    /// Jump to an address.
    Jump(u16),
}

pub(crate) fn length(data: &[u8]) -> u32 {
    u32::try_from(data.len()).unwrap_or(u32::MAX)
}

fn check_code(
    code: &[u8],
    load_address: u16,
    entry: Option<u16>,
    screen: bool,
) -> Result<Start, Error> {
    if code.is_empty() {
        return Err(Error::input(0, "the CODE is empty"));
    }
    let load = u32::from(load_address);
    let end = load.saturating_add(length(code));
    let top = if screen { RAM_END_WITH_SCREEN } else { RAM_END };
    if load < u32::from(BASIC_START) || end > top {
        return Err(Error::build(format!(
            "{} bytes of CODE at {load} end at {}; a C64 program{} must lie within {BASIC_START}–{}",
            code.len(),
            end - 1,
            if screen { " with a loading screen" } else { "" },
            top - 1
        )));
    }
    match entry {
        Some(entry) if u32::from(entry) < load || u32::from(entry) >= end => {
            Err(Error::argument(format!(
                "entry {entry} is outside the CODE, which occupies {load}–{}",
                end - 1
            )))
        }
        Some(entry) => jump(entry),
        None if load_address != BASIC_START => jump(load_address),
        None if starts_with_a_basic_line(code, BASIC_START) => Ok(Start::Run),
        None => Err(Error::argument(
            "the CODE loads at 2049 but doesn't start with a BASIC line, so RUN can't start it; give its --entry",
        )),
    }
}

/// Start at an address, unless the C64 has its BASIC ROM there.
fn jump(entry: u16) -> Result<Start, Error> {
    if (0xa000..0xc000).contains(&entry) {
        return Err(Error::argument(format!(
            "entry {entry} is beneath the BASIC ROM (40960–49151), which would run instead"
        )));
    }
    Ok(Start::Jump(entry))
}

/// Whether `data`, loaded at `basic_start`, starts with a line `RUN` can
/// follow: a link to the byte after the line's zero.
pub(crate) fn starts_with_a_basic_line(data: &[u8], basic_start: u16) -> bool {
    let [low, high, _, _, text @ ..] = data else {
        return false;
    };
    let link = u16::from_le_bytes([*low, *high]);
    text.iter()
        .take(256)
        .position(|b| *b == 0)
        .is_some_and(|end| usize::from(link) == usize::from(basic_start) + 4 + end + 1)
}

/// A picture as the VIC-II wants it.
pub(crate) struct Picture {
    bitmap: Vec<u8>,
    cells: Vec<u8>,
    /// Colour RAM and the background, for multicolour.
    multicolour: Option<(Vec<u8>, u8)>,
    border: u8,
}

fn picture(screen: &Screen<'_>) -> Result<Picture, Error> {
    if screen.border > 15 {
        return Err(Error::argument("--border is a colour 0 to 15"));
    }
    if screen.data.len() == koala::FILE_LEN {
        let image = koala::decode(screen.data).map_err(|e| Error::input(0, e.to_string()))?;
        return Ok(Picture {
            bitmap: image.bitmap,
            cells: image.screen_ram,
            multicolour: Some((image.color_ram, image.background)),
            border: screen.border,
        });
    }
    let image = art_studio::decode(screen.data).map_err(|_| {
        Error::input(
            0,
            format!(
                "the loading screen is {} bytes and is neither a Koala Painter nor an Art Studio picture",
                screen.data.len()
            ),
        )
    })?;
    Ok(Picture {
        bitmap: image.bitmap,
        cells: image.screen_ram,
        multicolour: None,
        border: screen.border,
    })
}

/// The BASIC line, `10 SYS2061` on the C64, and the machine code it calls.
pub(crate) fn loader(layout: Layout, start: Start, picture: Option<&Picture>) -> Vec<u8> {
    let [low, high] = (layout.basic_start + 10).to_le_bytes();
    let mut line = vec![low, high, 10, 0, 0x9e];
    // Four digits, wherever a Commodore's BASIC starts.
    line.extend(format!("{}", layout.basic_start + 12).bytes());
    line.extend([0, 0, 0]);
    debug_assert_eq!(line.len(), 12);
    let resident = resident(layout, start, picture.is_some());
    // The data's addresses depend on the code's length, which doesn't depend
    // on them.
    let base = layout.basic_start + 12;
    let length = setup(0, &resident, picture).len();
    #[allow(clippy::cast_possible_truncation)]
    let data = base + length as u16;
    let mut out = line;
    out.extend(setup(data, &resident, picture));
    out.extend(&resident);
    if let Some(picture) = picture {
        if let Some((colours, _)) = &picture.multicolour {
            out.extend(colours);
        }
        out.extend(&picture.cells);
        out.extend(&picture.bitmap);
    }
    out
}

/// Move the resident part and the picture into place. `data` is where they
/// were loaded: the resident part, colour RAM, the cells, then the bitmap.
fn setup(data: u16, resident: &[u8], picture: Option<&Picture>) -> Vec<u8> {
    let mut a = Asm::default();
    #[allow(clippy::cast_possible_truncation)]
    let size = resident.len() as u8;
    // LDX #size-1; loop: LDA data,X; STA $02A7,X; DEX; BPL loop
    a.immediate(0xa2, size - 1);
    a.absolute(0xbd, data);
    a.absolute(0x9d, RESIDENT);
    a.bytes(&[0xca, 0x10, 0xf7]);
    if let Some(picture) = picture {
        let mut from = data + u16::from(size);
        // Blank the screen while it changes.
        a.poke(0xd011, 0x0b);
        a.poke(0xd020, picture.border);
        if let Some((_, background)) = &picture.multicolour {
            a.poke(0xd021, *background);
            a.copy(from, COLOUR_RAM, 4);
            from += 1000;
        }
        a.copy(from, PICTURE_CELLS, 4);
        a.copy(from + 1000, PICTURE, 32);
        // The VIC-II's fourth bank, $C000-$FFFF: LDA $DD00; AND #$FC; STA $DD00
        a.absolute(0xad, 0xdd00);
        a.immediate(0x29, 0xfc);
        a.absolute(0x8d, 0xdd00);
        a.poke(0xd018, 0x38);
        let mode = if picture.multicolour.is_some() {
            0xd8
        } else {
            0xc8
        };
        a.poke(0xd016, mode);
        a.poke(0xd011, 0x3b);
    }
    a.absolute(0x4c, RESIDENT);
    a.0
}

/// Load the program over the loader, put the screen back, and start it.
fn resident(layout: Layout, start: Start, screen: bool) -> Vec<u8> {
    let build = |name: u16| {
        let mut a = Asm::default();
        // SETNAM
        #[allow(clippy::cast_possible_truncation)]
        a.immediate(0xa9, CODE_NAME.len() as u8);
        a.immediate(0xa2, name.to_le_bytes()[0]);
        a.immediate(0xa0, name.to_le_bytes()[1]);
        a.absolute(0x20, 0xffbd);
        // SETLFS, on the device this was loaded from, at the file's own address
        a.immediate(0xa9, 1);
        a.immediate(0xa6, 0xba);
        a.immediate(0xa0, 1);
        a.absolute(0x20, 0xffba);
        // LOAD, which returns the end in X and Y and an error in carry
        a.immediate(0xa9, 0);
        a.absolute(0x20, 0xffd5);
        if start == Start::Run {
            // STX $2D; STY $2E: where BASIC keeps its variables
            a.bytes(&[0x86, 0x2d, 0x84, 0x2e]);
        }
        if screen {
            // PHP; LDA $DD00; ORA #3; STA $DD00; JSR CINT; PLP
            a.bytes(&[0x08]);
            a.absolute(0xad, 0xdd00);
            a.immediate(0x09, 3);
            a.absolute(0x8d, 0xdd00);
            a.absolute(0x20, 0xff81);
            a.bytes(&[0x28]);
        }
        // BCS to the error below, over the jump
        match start {
            Start::Jump(entry) => {
                a.immediate(0xb0, 3);
                a.absolute(0x4c, entry);
            }
            Start::Run => {
                a.immediate(0xb0, 9);
                // Relink the lines, CLR, and run from the first, as RUN does
                a.absolute(0x20, layout.relink);
                a.absolute(0x20, layout.clear);
                a.absolute(0x4c, layout.run);
            }
        }
        // ?LOAD ERROR: LDX #29; JMP ($0300)
        a.immediate(0xa2, 29);
        a.absolute(0x6c, 0x0300);
        a.0
    };
    #[allow(clippy::cast_possible_truncation)]
    let name = RESIDENT + build(0).len() as u16;
    let mut out = build(name);
    out.extend(CODE_NAME.bytes());
    debug_assert!(out.len() <= usize::from(RESIDENT_END - RESIDENT));
    out
}

/// Just enough of a 6502 assembler for the loader.
#[derive(Default)]
struct Asm(Vec<u8>);

impl Asm {
    fn bytes(&mut self, bytes: &[u8]) {
        self.0.extend(bytes);
    }

    /// An instruction with a one-byte operand.
    fn immediate(&mut self, opcode: u8, value: u8) {
        self.bytes(&[opcode, value]);
    }

    /// An instruction with an address.
    fn absolute(&mut self, opcode: u8, address: u16) {
        let [low, high] = address.to_le_bytes();
        self.bytes(&[opcode, low, high]);
    }

    /// `LDA #value; STA address`
    fn poke(&mut self, address: u16, value: u8) {
        self.immediate(0xa9, value);
        self.absolute(0x8d, address);
    }

    /// Copy whole pages, through the zero-page pointers BASIC leaves free.
    fn copy(&mut self, from: u16, to: u16, pages: u8) {
        for (at, address) in [(0xfb, from), (0xfd, to)] {
            let [low, high] = address.to_le_bytes();
            self.immediate(0xa9, low);
            self.immediate(0x85, at);
            self.immediate(0xa9, high);
            self.immediate(0x85, at + 1);
        }
        self.immediate(0xa0, 0);
        self.immediate(0xa2, pages);
        // loop: LDA ($FB),Y; STA ($FD),Y; INY; BNE loop; INC $FC; INC $FE;
        // DEX; BNE loop
        self.bytes(&[
            0xb1, 0xfb, 0x91, 0xfd, 0xc8, 0xd0, 0xf9, 0xe6, 0xfc, 0xe6, 0xfe, 0xca, 0xd0, 0xf2,
        ]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(code: &[u8], load_address: u16, entry: Option<u16>) -> Program<'_> {
        Program::Code {
            code,
            load_address,
            entry,
        }
    }

    /// `10 SYS2061` and an RTS.
    const STUB: [u8; 13] = [
        0x0b, 0x08, 10, 0, 0x9e, b'2', b'0', b'6', b'1', 0, 0, 0, 0x60,
    ];

    #[test]
    fn a_program_run_can_start_goes_on_by_itself() {
        let made = files(&code(&STUB, 0x0801, None), None).unwrap();
        assert_eq!(made.first.data, STUB);
        assert_eq!(made.code, None);
        let made = files(&Program::Basic("10 PRINT\n"), None).unwrap();
        assert_eq!(made.first.data, [0x07, 0x08, 10, 0, 0x99, 0, 0, 0]);
        assert_eq!(made.code, None);
        assert_eq!(files(&Program::Basic("PRINT\n"), None).unwrap_err().line, 1);
    }

    #[test]
    fn anything_else_gets_a_loader() {
        for (load, entry) in [(0xc000, None), (0x0801, Some(0x0801))] {
            let made = files(&code(&STUB, load, entry), None).unwrap();
            assert_eq!(made.first.load_address, BASIC_START);
            assert!(starts_with_a_basic_line(&made.first.data, BASIC_START));
            let code = made.code.unwrap();
            assert_eq!((code.load_address, &code.data[..]), (load, &STUB[..]));
        }
        let bare = files(&code(&[0x60], 0x0801, None), None).unwrap_err();
        assert!(bare.message.contains("--entry"), "{bare}");
    }

    #[test]
    fn the_resident_part_fits_the_space_the_c64_leaves() {
        for start in [Start::Run, Start::Jump(0xc000)] {
            for screen in [false, true] {
                let size = resident(LAYOUT, start, screen).len();
                assert!(size <= usize::from(RESIDENT_END - RESIDENT), "{size}");
            }
        }
    }

    #[test]
    fn a_picture_travels_with_the_loader() {
        let mut image = koala::Koala::blank();
        image.bitmap.fill(0x1b);
        image.screen_ram.fill(0x25);
        image.color_ram.fill(7);
        let koala = koala::encode(&image).unwrap();
        let mut image = art_studio::ArtStudio::blank();
        image.bitmap.fill(0x5a);
        let hires = art_studio::encode(&image).unwrap();
        let made = |data, border| {
            let screen = Screen { data, border };
            files(&code(&[0x60], 0xc000, None), Some(&screen))
        };
        let multicolour = made(&koala, 0).unwrap().first.data;
        assert!(multicolour.ends_with(&[0x1b; 8000]));
        assert_eq!(multicolour[multicolour.len() - 9000], 0x25);
        assert_eq!(multicolour[multicolour.len() - 10_000], 7);
        assert!(
            made(&hires, 15)
                .unwrap()
                .first
                .data
                .ends_with(&[0x5a; 8000])
        );
        assert!(made(&hires, 16).is_err());
        assert!(made(&[0; 100], 0).is_err());
    }

    #[test]
    fn a_program_must_fit_the_ram_it_loads_into() {
        let picture = koala::encode(&koala::Koala::blank()).unwrap();
        let screen = Screen {
            data: &picture,
            border: 0,
        };
        let all = vec![0; 0xd000 - 0x0900];
        assert!(files(&code(&all, 0x0900, None), None).is_ok());
        assert!(files(&code(&all, 0x0901, None), None).is_err());
        assert!(files(&code(&all, 0x0900, None), Some(&screen)).is_err());
        assert!(files(&code(&all[0x400..], 0x0900, None), Some(&screen)).is_ok());
        assert!(files(&code(&[0x60], 0x0800, None), None).is_err());
        assert!(files(&code(&[], 0xc000, None), None).is_err());
        assert!(files(&code(&[0x60], 0xa000, None), None).is_err());
        assert!(files(&code(&all, 0x0900, Some(0xbfff)), None).is_err());
        assert!(files(&code(&all, 0x0900, Some(0xc000)), None).is_ok());
        assert!(files(&code(&[0x60], 0xc000, Some(0xc001)), None).is_err());
        let lines = |n: usize| -> String {
            (1..=n)
                .map(|n| format!("{n} REM{}\n", "A".repeat(70)))
                .collect()
        };
        assert!(files(&Program::Basic(&lines(500)), None).is_ok());
        assert!(files(&Program::Basic(&lines(520)), None).is_err());
    }
}
