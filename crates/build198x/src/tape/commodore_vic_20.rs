//! Master a VIC-20 program tape (`build198x tape --machine commodore-vic-20`),
//! in the format the VIC-20's own KERNAL writes, so SHIFT and RUN/STOP load and
//! start it on an unmodified machine.
//!
//! It is a C64 tape ([`commodore_c64`](super::commodore_c64)) at another speed,
//! and holds the files [`vic20`](crate::vic20) works out.

use super::commodore_c64::{Built, check_name, record};
use crate::basic::Error;
use crate::c64::Program;
use crate::vic20::{Memory, files};
use format198x_commodore_c64_tap::TapSystem;
use format198x_commodore_cassette::Timing;

/// Compose the tape. `name` is the first file's.
///
/// # Errors
/// Refuses whatever [`files`] does, and a name that isn't up to 16 capitals,
/// digits, spaces, full stops and hyphens.
pub fn build(program: &Program<'_>, memory: Memory, name: &str) -> Result<Built, Error> {
    check_name(name)?;
    record(
        files(program, memory)?,
        name,
        &Timing::VIC_20,
        TapSystem::Vic20,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use format198x_commodore_c64_tap::{TapVideo, parse_tap};
    use format198x_commodore_cassette::Program as TapeFile;

    #[test]
    fn a_program_and_its_loader_go_onto_a_vic_20_tape() {
        let program = Program::Code {
            code: &[0x60],
            load_address: 0x1a00,
            entry: None,
        };
        let built = build(&program, Memory::Unexpanded, "GAME").unwrap();
        let tape = parse_tap(&built.bytes).unwrap();
        assert_eq!((tape.system, tape.video), (TapSystem::Vic20, TapVideo::Pal));
        assert_eq!(tape.pulses[0], 352);
        let files = TapeFile::read_all(&tape.pulses);
        let files: Vec<_> = files.into_iter().map(Result::unwrap).collect();
        let listed: Vec<_> = (files.iter())
            .map(|f| (&f.name[..], f.load_address))
            .collect();
        assert_eq!(listed, [(&b"GAME"[..], 0x1001), (&b"CODE"[..], 0x1a00)]);
        assert!(build(&program, Memory::Unexpanded, "game").is_err());
        assert!(build(&program, Memory::Unexpanded, "").is_err());
    }
}
