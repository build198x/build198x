//! Sinclair ZX Spectrum graphics capabilities.
//!
//! Authored from Chris Smith, *The ZX Spectrum ULA* (ZX Design and Media,
//! 2010), chapters 8, 12 and 15, with the *Complete Spectrum ROM
//! Disassembly* (Ian Logan and Frank O'Hara, Melbourne House, 1983) for the
//! pixel-address routine:
//!
//! - Paper bitmap is 256×192 pixels, 1 bit per pixel.
//! - The attribute table covers 32×24 cells of 8×8 pixels, one byte per
//!   cell.
//! - Attribute byte `FBPPPIII`: FLASH, BRIGHT, 3-bit PAPER, 3-bit INK.
//! - BRIGHT applies to INK and PAPER together — one brightness per cell,
//!   never mixed.
//! - Black is shared across the brightness halves: 8 colours × 2 levels
//!   gives 15 distinct colours rendered from 16 indices.
//!
//! **Out of converter scope, noted not modelled:** the FLASH bit (attribute
//! bit 7, swaps INK/PAPER every 16 frames). A converted
//! image always ships FLASH=0.
//!
//! **Border:** the sources document border *timing* (T-state budgets for
//! border-time work) but no paper-relative border pixel geometry, so
//! [`MachineGraphics::border`]-level data is `None` here.
//!
//! **Sprites:** the Spectrum has no sprite hardware. Its one profile is the
//! software masked sprite, authored from the masked-sprite routines in
//! Dean Belfield's lib-spectrum (<https://github.com/breakintoprogram/lib-spectrum>)
//! and the bit order in the sources above.

use crate::{
    CellGrid, ConstraintRule, MachineGraphics, NamedPalette, PaletteModel, PixelEncoding, Ratio,
    Rgb, ScreenMode, ShowThrough, SpriteColour, SpriteLayout, SpriteProfile, rgb,
};

/// `emu198x-v1`: transcription of Emu198x's Spectrum palette — the charter's
/// labelled emulator-table exception (the 198x family's decision *`mediaspec198x`: the shared media capability-spec layer* (private), § 4). Source: `Emu198x/crates/common-sinclair-zx-spectrum/src/palette.rs`
/// (`SPECTRUM_PALETTE`), which derives normal = 0xC2 / bright = 0xFF per
/// active primary from Smith Table 16-1 emitter currents. Indices 0–7
/// normal, 8–15 bright; indices 0 and 8 are both black.
const EMU198X_V1: &[Rgb] = &[
    rgb(0x00, 0x00, 0x00), // 0: black
    rgb(0x00, 0x00, 0xC2), // 1: blue
    rgb(0xC2, 0x00, 0x00), // 2: red
    rgb(0xC2, 0x00, 0xC2), // 3: magenta
    rgb(0x00, 0xC2, 0x00), // 4: green
    rgb(0x00, 0xC2, 0xC2), // 5: cyan
    rgb(0xC2, 0xC2, 0x00), // 6: yellow
    rgb(0xC2, 0xC2, 0xC2), // 7: white
    rgb(0x00, 0x00, 0x00), // 8: bright black (== black)
    rgb(0x00, 0x00, 0xFF), // 9: bright blue
    rgb(0xFF, 0x00, 0x00), // 10: bright red
    rgb(0xFF, 0x00, 0xFF), // 11: bright magenta
    rgb(0x00, 0xFF, 0x00), // 12: bright green
    rgb(0x00, 0xFF, 0xFF), // 13: bright cyan
    rgb(0xFF, 0xFF, 0x00), // 14: bright yellow
    rgb(0xFF, 0xFF, 0xFF), // 15: bright white
];

// A second interpretation with the classic normal = 192 / bright = 255
// levels (the table Fuse and many other emulators use) was removed here:
// transcribing it from third-party emulator code violates the charter's
// emu198x-*-only transcription rule (the 198x family's decision *`mediaspec198x`: the shared media capability-spec layer* (private),
// § 4 — the labelled exception covers Emu198x's own tables, nothing else).
// Re-add it (as e.g. `levels192-v1`) once a primary
// source documents those levels with provenance.

/// The software masked sprite: drawn into the standard screen's bitmap, so
/// it takes the screen's 1 bit per pixel and its attribute rule.
const SOFTWARE_MASKED: SpriteProfile = SpriteProfile {
    name: "software-masked",
    mode: "standard",
    // Sprite rows are written a byte at a time into screen bytes of 8
    // pixels (lib-spectrum's masked sprite routine), so widths
    // are whole bytes; any number of rows can be drawn.
    width_step: 8,
    height_step: 1,
    max_width: None,
    max_height: None,
    // 1 bit per pixel, leftmost pixel in bit 7: Chris Smith, *The ZX
    // Spectrum ULA* (ZX Design and Media, 2010), chapter 15.
    pixels: PixelEncoding::Packed { bits_per_pixel: 1 },
    colour: SpriteColour::ScreenCells,
    // screen' = (screen AND mask) OR data; mask 1 = background shows,
    // 0 = covered: Dean Belfield's lib-spectrum masked sprite routine.
    show_through: ShowThrough::Mask,
    // Separate blocks are the family's layout, chosen for teaching
    // (Code198x/docs/plans/2026-12-03-sprite-course.md, "Decided").
    layout: SpriteLayout::SeparateBlocks,
    notes: "Pre-shifted copies for pixel-by-pixel movement, and \
            interleaved mask-and-data pairs as lib-spectrum stores them, \
            exist but are not modelled. Source: \
            Dean Belfield's lib-spectrum \
            (https://github.com/breakintoprogram/lib-spectrum).",
};

/// The ZX Spectrum graphics description.
pub const MACHINE: MachineGraphics = MachineGraphics {
    id: "sinclair-zx-spectrum",
    name: "Sinclair ZX Spectrum",
    modes: &[ScreenMode {
        name: "standard",
        // 256×192 paper, 32×24 cells of 8×8: Chris Smith, *The ZX Spectrum
        // ULA* (ZX Design and Media, 2010), chapters 8 and 12.
        paper_width: 256,
        paper_height: 192,
        // The Spectrum has a single pixel shape (no double-wide mode), so
        // its pixel is the machine baseline 1:1 — see the mode-relative
        // pixel-aspect convention on `ScreenMode::pixel_aspect`.
        pixel_aspect: Ratio::SQUARE,
        // 8×8 cell, INK + PAPER = 2 free colours per cell (brightness
        // coupling lives in the constraint rule).
        cell: Some(CellGrid {
            width: 8,
            height: 8,
            free_colours: 2,
        }),
        constraint: ConstraintRule::SpectrumAttr,
        // TODO(emu198x-harness): the sources document border timing, not
        // paper-relative border pixel geometry; refine from the Emu198x
        // framebuffer once the smoke harness lands.
        border: None,
    }],
    palette: PaletteModel::Fixed(&[NamedPalette {
        name: "emu198x-v1",
        source: "Emu198x/crates/common-sinclair-zx-spectrum/src/palette.rs",
        colours: EMU198X_V1,
    }]),
    default_interpretation: Some("emu198x-v1"),
    notes: "FLASH (attribute bit 7) exists but is out of converter scope; \
            converted images ship FLASH=0. Source: \
            Chris Smith, The ZX Spectrum ULA (ZX Design and Media, 2010), \
            chapter 12.",
    sprites: &[SOFTWARE_MASKED],
};
