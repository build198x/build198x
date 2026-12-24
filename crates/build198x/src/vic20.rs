//! What a VIC-20 program needs in front of it to start from disk or tape.
//!
//! It works as the C64's does ([`c64`](crate::c64)), with one difference:
//! where BASIC programs start depends on the RAM fitted. A program made for
//! one amount of memory doesn't start with another.
//!
//! There is no loading screen. The VIC-20 draws pictures by redefining its
//! characters, and has no common file for one.

use crate::basic::{Error, Machine, lint};
use crate::c64::{File, Files, Layout, Program, Start, length, loader, starts_with_a_basic_line};
use format198x_commodore_c64_bas as bas;

/// The RAM a VIC-20 has fitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Memory {
    /// None added.
    #[default]
    Unexpanded,
    /// 3K.
    Ram3K,
    /// 8K.
    Ram8K,
    /// 16K.
    Ram16K,
    /// 24K.
    Ram24K,
}

impl Memory {
    /// Every choice, with the name the commands use, least first.
    pub const ALL: [(&'static str, Self); 5] = [
        ("none", Self::Unexpanded),
        ("3k", Self::Ram3K),
        ("8k", Self::Ram8K),
        ("16k", Self::Ram16K),
        ("24k", Self::Ram24K),
    ];

    /// The memory a name means.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(n, _)| *n == name).map(|(_, m)| *m)
    }

    /// Its name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Unexpanded => "none",
            Self::Ram3K => "3k",
            Self::Ram8K => "8k",
            Self::Ram16K => "16k",
            Self::Ram24K => "24k",
        }
    }

    /// Where BASIC programs start.
    #[must_use]
    pub fn basic_start(self) -> u16 {
        match self {
            Self::Unexpanded => 0x1001,
            Self::Ram3K => 0x0401,
            _ => 0x1201,
        }
    }

    /// One past the last address a program can use. The screen follows up to
    /// 3K, and the end of the RAM after that.
    #[must_use]
    pub fn ram_end(self) -> u16 {
        match self {
            Self::Unexpanded | Self::Ram3K => 0x1e00,
            Self::Ram8K => 0x4000,
            Self::Ram16K => 0x6000,
            Self::Ram24K => 0x8000,
        }
    }

    fn layout(self) -> Layout {
        Layout {
            basic_start: self.basic_start(),
            relink: 0xc533,
            clear: 0xc659,
            run: 0xc7ae,
        }
    }
}

/// Work out the files a program needs, as [`c64::files`](crate::c64::files)
/// does.
///
/// # Errors
/// Refuses a program outside the memory, an entry outside the program, a
/// program with a BASIC line for a different amount of memory, one where BASIC
/// starts with no entry and no BASIC line, and a listing that fails lint.
pub fn files(program: &Program<'_>, memory: Memory) -> Result<Files, Error> {
    match *program {
        Program::Basic(source) => {
            let machine = Machine::CommodoreVic20(memory);
            if let Some(first) = lint::check(machine, source)?.first() {
                return Err(Error::input(first.line, first.message.clone()));
            }
            Ok(Files {
                first: listing(source, memory)?,
                code: None,
            })
        }
        Program::Code {
            code,
            load_address,
            entry,
        } => {
            let start = check_code(code, load_address, entry, memory)?;
            let file = File {
                load_address,
                data: code.to_vec(),
            };
            Ok(match start {
                Start::Run => Files {
                    first: file,
                    code: None,
                },
                Start::Jump(_) => Files {
                    first: File {
                        load_address: memory.basic_start(),
                        data: loader(memory.layout(), start, None),
                    },
                    code: Some(file),
                },
            })
        }
    }
}

/// A listing as this memory's BASIC stores it.
///
/// # Errors
/// Returns the tokeniser's error, and refuses a program that doesn't fit.
pub fn listing(source: &str, memory: Memory) -> Result<File, Error> {
    // The tokeniser stores a program for the C64. Only its load address and
    // the links between lines depend on the machine.
    let mut data = bas::tokenise(source)?.bytes[2..].to_vec();
    let start = memory.basic_start();
    let room = u32::from(memory.ram_end() - start);
    if length(&data) > room {
        return Err(Error::build(format!(
            "the BASIC program is {} bytes; a VIC-20 {} has room for {room}",
            data.len(),
            described(memory),
        )));
    }
    let mut at = 0;
    while let Some([low, high]) = data
        .get(at..at + 2)
        .and_then(|l| <[u8; 2]>::try_from(l).ok())
    {
        let link = u16::from_le_bytes([low, high]);
        if link == 0 {
            break;
        }
        let offset = link - crate::c64::BASIC_START;
        data[at..at + 2].copy_from_slice(&(start + offset).to_le_bytes());
        at = usize::from(offset);
    }
    Ok(File {
        load_address: start,
        data,
    })
}

fn described(memory: Memory) -> String {
    match memory {
        Memory::Unexpanded => "with no RAM added".to_owned(),
        _ => format!("with {} added", memory.name().to_uppercase()),
    }
}

fn check_code(
    code: &[u8],
    load_address: u16,
    entry: Option<u16>,
    memory: Memory,
) -> Result<Start, Error> {
    if code.is_empty() {
        return Err(Error::input(0, "the CODE is empty"));
    }
    // A BASIC line made for other memory would be run as machine code.
    if entry.is_none() && load_address != memory.basic_start() {
        let made_for = Memory::ALL.iter().find(|(_, m)| {
            m.basic_start() == load_address && starts_with_a_basic_line(code, load_address)
        });
        if let Some((name, other)) = made_for {
            return Err(Error::argument(format!(
                "the CODE starts with a BASIC line for a VIC-20 {}; give --ram {name}{}, or its --entry",
                described(*other),
                if *other == Memory::Ram8K {
                    " or more"
                } else {
                    ""
                },
            )));
        }
    }
    let load = u32::from(load_address);
    let end = load.saturating_add(length(code));
    let fits = |m: Memory| load >= u32::from(m.basic_start()) && end <= u32::from(m.ram_end());
    if !fits(memory) {
        let hint = (Memory::ALL.iter().find(|(_, m)| fits(*m)))
            .map_or_else(String::new, |(name, _)| {
                format!("; it fits with --ram {name}")
            });
        return Err(Error::build(format!(
            "{} bytes of CODE at {load} end at {}; a VIC-20 {} has room at {}–{}{hint}",
            code.len(),
            end - 1,
            described(memory),
            memory.basic_start(),
            memory.ram_end() - 1,
        )));
    }
    match entry {
        Some(entry) if u32::from(entry) < load || u32::from(entry) >= end => {
            Err(Error::argument(format!(
                "entry {entry} is outside the CODE, which occupies {load}–{}",
                end - 1
            )))
        }
        Some(entry) => Ok(Start::Jump(entry)),
        None if load_address != memory.basic_start() => Ok(Start::Jump(load_address)),
        None if starts_with_a_basic_line(code, load_address) => Ok(Start::Run),
        None => Err(Error::argument(format!(
            "the CODE loads at {load} but doesn't start with a BASIC line, so RUN can't start it; give its --entry"
        ))),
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

    /// `10 SYS4109` and an RTS, for a VIC-20 with no RAM added.
    const STUB: [u8; 13] = [
        0x0b, 0x10, 10, 0, 0x9e, b'4', b'1', b'0', b'9', 0, 0, 0, 0x60,
    ];

    #[test]
    fn a_listing_is_stored_where_this_memory_keeps_it() {
        for (memory, page) in [
            (Memory::Unexpanded, 0x10),
            (Memory::Ram3K, 0x04),
            (Memory::Ram8K, 0x12),
            (Memory::Ram24K, 0x12),
        ] {
            let file = files(&Program::Basic("10 PRINT\n20 END\n"), memory).unwrap();
            assert_eq!(file.code, None);
            assert_eq!(file.first.load_address, u16::from_le_bytes([1, page]));
            assert_eq!(
                file.first.data,
                [0x07, page, 10, 0, 0x99, 0, 0x0d, page, 20, 0, 0x80, 0, 0, 0]
            );
        }
        let long: String = (1..=50)
            .map(|n| format!("{n} REM{}\n", "A".repeat(70)))
            .collect();
        let error = files(&Program::Basic(&long), Memory::Unexpanded).unwrap_err();
        assert!(error.message.contains("room for 3583"), "{error}");
        assert!(files(&Program::Basic(&long), Memory::Ram8K).is_ok());
    }

    #[test]
    fn run_starts_a_program_with_its_own_line() {
        let made = files(&code(&STUB, 0x1001, None), Memory::Unexpanded).unwrap();
        assert_eq!((made.first.data, made.code), (STUB.to_vec(), None));
        let bare = files(&code(&[0x60], 0x1001, None), Memory::Unexpanded).unwrap_err();
        assert!(bare.message.contains("--entry"), "{bare}");
    }

    #[test]
    fn a_line_for_other_memory_is_refused() {
        let error = files(&code(&STUB, 0x1001, None), Memory::Ram3K).unwrap_err();
        assert!(error.message.contains("--ram none"), "{error}");
        let mut stub = STUB;
        stub[1] = 0x12;
        let error = files(&code(&stub, 0x1201, None), Memory::Unexpanded).unwrap_err();
        assert!(error.message.contains("--ram 8k or more"), "{error}");
        assert!(files(&code(&stub, 0x1201, None), Memory::Ram16K).is_ok());
        assert!(files(&code(&stub, 0x1201, Some(0x120d)), Memory::Unexpanded).is_ok());
    }

    #[test]
    fn anything_else_gets_a_loader() {
        for (_, memory) in Memory::ALL {
            let start = memory.basic_start();
            let made = files(&code(&[0x60; 9], 0x1a00, None), memory).unwrap();
            assert_eq!(made.first.load_address, start);
            assert!(starts_with_a_basic_line(&made.first.data, start));
            let digits = format!("{}", start + 12);
            assert_eq!(&made.first.data[5..9], digits.as_bytes());
            assert_eq!(made.code.unwrap().load_address, 0x1a00);
        }
    }

    #[test]
    fn a_program_must_fit_the_memory() {
        for (_, memory) in Memory::ALL {
            let (start, end) = (memory.basic_start(), memory.ram_end());
            let all = vec![0x60; usize::from(end - start)];
            assert!(files(&code(&all, start, Some(start)), memory).is_ok());
            assert!(files(&code(&all, start + 1, None), memory).is_err());
            assert!(files(&code(&all, start - 1, None), memory).is_err());
            assert!(files(&code(&all, start, Some(end)), memory).is_err());
        }
        let error = files(&code(&[0x60], 0x3fff, None), Memory::Unexpanded).unwrap_err();
        assert!(error.message.contains("fits with --ram 8k"), "{error}");
        assert!(files(&code(&[], 0x1a00, None), Memory::Unexpanded).is_err());
    }
}
