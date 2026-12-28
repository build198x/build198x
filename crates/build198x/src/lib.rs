//! The `build198x` library — the build-tools pipeline's reusable layers.
//!
//! Wave 1 ships the [`format`] codec tree (Spectrum SCR, C64 Koala, C64 Art
//! Studio hires, Amiga IFF/ILBM) and the [`convert`] pipeline (normalise →
//! linear-light resize → quantise → per-cell constraint search → dither →
//! indexed output, bridged into the codecs). The CLI wiring arrives in a
//! later unit; the binary target stays a stub until then.
//!
//! The [`beeper`] module is the audio lane's first tool (opened by
//! `decisions/demand-gate-beeper-phrases.md`): Spectrum beeper-phrase
//! notation in, audition WAV + phrase assembly out.
//!
//! The [`basic`] module (opened by `decisions/demand-gate-basic.md`) builds a
//! numbered BASIC listing into the file its machine loads, using the
//! Format198x tokenisers: a Spectrum `.tap` or a C64 `.prg`.
//!
//! The [`tape`] module (opened by `decisions/demand-gate-tape-master.md`)
//! masters a loader, a loading screen and a program onto one tape, one
//! submodule per machine; the ZX Spectrum's writes a `.tap`.
//!
//! The [`dfs`] module (opened by `decisions/demand-gate-dfs.md`) masters a BBC
//! Micro disc that starts its program with SHIFT and BREAK.
//!
//! Module layout and dependency discipline follow
//! `decisions/module-and-crate-naming.md`: codec modules mirror the crate
//! names they would become if a second consumer makes a split real, and
//! they depend on nothing but `core`/`std`; `convert::*` may depend on
//! `mediaspec198x` and `image`; `beeper::*` is `std`-only.

pub mod amiga_title;
pub mod amsdos;
pub mod basic;
pub mod beeper;
pub mod c64;
pub mod convert;
pub mod crt;
pub mod d64;
pub mod dfs;
pub mod format;
pub mod gemdos;
pub mod msxdos;
pub mod plus3;
mod plus3_reader;
pub mod spectrum_banks;
pub mod tape;
pub mod tiles;
pub mod vic20;
