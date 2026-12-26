//! Tape mastering: putting a program, and whatever loads it, onto one tape,
//! per machine. Tape formats share an extension but nothing else (a
//! Spectrum `.tap` is a block stream, a C64 `.tap` a pulse recording), so
//! each machine has its own module, named by manufacturer and system as the
//! format crates are (`decisions/module-and-crate-naming.md`).

pub mod acorn_bbc_micro;
pub mod amstrad_cpc;
pub mod commodore_c64;
pub mod commodore_vic_20;
pub mod microsoft_msx1;
pub mod sinclair_zx_spectrum;

/// The machine ids `build198x tape --machine` accepts, as `mediaspec198x`
/// and `build198x basic` spell them.
pub const MACHINES: &[&str] = &[
    "acorn-bbc-micro",
    "amstrad-cpc",
    "commodore-c64",
    "commodore-vic-20",
    "microsoft-msx1",
    "sinclair-zx-spectrum",
];
