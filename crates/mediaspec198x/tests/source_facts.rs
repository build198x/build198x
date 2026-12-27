//! Checks of authored values against their cited sources.
//!
//! Each assertion restates a fact from the primary source the spec module
//! cites, so a drift in the spec data is caught against the documented
//! value, not against itself. Palette interpretations are asserted as
//! **full tables**, not spot entries: interpretation names are
//! content-versioned and frozen (a published name never changes its
//! values), so transcribing every entry here freezes each table
//! mechanically — any edit to a shipped table fails the test and forces a
//! new `…-v2` name instead.

use mediaspec198x::{
    ConstraintRule, PaletteModel, PixelEncoding, Ratio, Rgb, ShowThrough, SpriteColour,
    SpriteLayout, machine, rgb,
};

/// Spectrum paper is 256×192 with 32×24 cells of 8×8
/// (Chris Smith, *The ZX Spectrum ULA*, ZX Design and Media, 2010,
/// chapters 8 and 12).
#[test]
fn spectrum_standard_mode_geometry() {
    let m = machine("sinclair-zx-spectrum").expect("machine");
    let mode = m.mode("standard").expect("mode");
    assert_eq!((mode.paper_width, mode.paper_height), (256, 192));
    let cell = mode.cell.expect("cell grid");
    assert_eq!((cell.width, cell.height), (8, 8));
    assert_eq!(mode.paper_width / u16::from(cell.width), 32);
    assert_eq!(mode.paper_height / u16::from(cell.height), 24);
    assert_eq!(cell.free_colours, 2); // INK + PAPER
    assert_eq!(mode.constraint, ConstraintRule::SpectrumAttr);
}

/// The Spectrum's sprites are software masked sprites drawn into the
/// standard screen: whole-byte widths, 1 bit per pixel, the attribute rule,
/// and a mask ANDed under the data
/// (Dean Belfield's lib-spectrum masked sprite routines,
/// <https://github.com/breakintoprogram/lib-spectrum>; Chris Smith, *The ZX
/// Spectrum ULA*, ZX Design and Media, 2010, chapter 15).
#[test]
fn spectrum_software_masked_sprite() {
    let m = machine("sinclair-zx-spectrum").expect("machine");
    assert_eq!(m.sprites.len(), 1, "the Spectrum has no sprite hardware");
    let sprite = m.sprite("software-masked").expect("sprite profile");
    assert_eq!(sprite.mode, "standard");
    assert_eq!((sprite.width_step, sprite.height_step), (8, 1));
    assert_eq!((sprite.max_width, sprite.max_height), (None, None));
    assert_eq!(sprite.pixels, PixelEncoding::Packed { bits_per_pixel: 1 });
    assert_eq!(sprite.colour, SpriteColour::ScreenCells);
    assert_eq!(sprite.show_through, ShowThrough::Mask);
    assert_eq!(sprite.layout, SpriteLayout::SeparateBlocks);
    let mode = m.mode(sprite.mode).expect("sprite mode");
    assert_eq!(mode.constraint, ConstraintRule::SpectrumAttr);
}

/// Spectrum `emu198x-v1` matches the transcribed table in
/// `Emu198x/crates/common-sinclair-zx-spectrum/src/palette.rs`
/// (normal primaries 0xC2, bright 0xFF, black shared across halves) —
/// full table, freezing the content-versioned name.
#[test]
fn spectrum_emu198x_v1_matches_transcription() {
    let m = machine("sinclair-zx-spectrum").expect("machine");
    let p = m.interpretation("emu198x-v1").expect("interpretation");
    let expected: &[Rgb] = &[
        rgb(0x00, 0x00, 0x00), // 0: black
        rgb(0x00, 0x00, 0xC2), // 1: blue
        rgb(0xC2, 0x00, 0x00), // 2: red
        rgb(0xC2, 0x00, 0xC2), // 3: magenta
        rgb(0x00, 0xC2, 0x00), // 4: green
        rgb(0x00, 0xC2, 0xC2), // 5: cyan
        rgb(0xC2, 0xC2, 0x00), // 6: yellow
        rgb(0xC2, 0xC2, 0xC2), // 7: white
        rgb(0x00, 0x00, 0x00), // 8: bright black (== black, shared)
        rgb(0x00, 0x00, 0xFF), // 9: bright blue
        rgb(0xFF, 0x00, 0x00), // 10: bright red
        rgb(0xFF, 0x00, 0xFF), // 11: bright magenta
        rgb(0x00, 0xFF, 0x00), // 12: bright green
        rgb(0x00, 0xFF, 0xFF), // 13: bright cyan
        rgb(0xFF, 0xFF, 0x00), // 14: bright yellow
        rgb(0xFF, 0xFF, 0xFF), // 15: bright white
    ];
    assert_eq!(p.colours, expected);
    assert_eq!(
        p.source,
        "Emu198x/crates/common-sinclair-zx-spectrum/src/palette.rs"
    );
}

/// C64 multicolour bitmap is 160×200 in double-wide (2:1) pixels with 4×8
/// cells, three free per-cell colours, and a 16-colour palette
/// (*Commodore 64 Programmer's Reference Guide*, Commodore, 1983,
/// chapter 3).
#[test]
fn c64_multicolour_mode_geometry() {
    let m = machine("commodore-c64").expect("machine");
    let mode = m.mode("multicolour-bitmap").expect("mode");
    assert_eq!((mode.paper_width, mode.paper_height), (160, 200));
    assert_eq!(mode.pixel_aspect, Ratio::new(2, 1));
    let cell = mode.cell.expect("cell grid");
    assert_eq!((cell.width, cell.height), (4, 8));
    assert_eq!(cell.free_colours, 3);
    assert_eq!(mode.constraint, ConstraintRule::C64Multicolour);
    // 16 hardware colours in every interpretation.
    let PaletteModel::Fixed(palettes) = m.palette else {
        panic!("C64 should have a fixed palette");
    };
    assert!(palettes.iter().all(|p| p.colours.len() == 16));
}

/// C64 hires bitmap is 320×200, square against the machine baseline, 8×8
/// cells with two free colours (same synthesis, § 5 "Standard bitmap mode").
#[test]
fn c64_hires_mode_geometry() {
    let m = machine("commodore-c64").expect("machine");
    let mode = m.mode("hires-bitmap").expect("mode");
    assert_eq!((mode.paper_width, mode.paper_height), (320, 200));
    assert_eq!(mode.pixel_aspect, Ratio::SQUARE);
    let cell = mode.cell.expect("cell grid");
    assert_eq!((cell.width, cell.height, cell.free_colours), (8, 8, 2));
    assert_eq!(mode.constraint, ConstraintRule::C64Hires);
}

/// C64 `emu198x-v1` matches the transcribed table in
/// `Emu198x/crates/mos-vic-ii/src/palette.rs` (ARGB32 with the alpha byte
/// dropped) — full table, freezing the content-versioned name.
#[test]
fn c64_emu198x_v1_matches_transcription() {
    let m = machine("commodore-c64").expect("machine");
    let p = m.interpretation("emu198x-v1").expect("interpretation");
    let expected: &[Rgb] = &[
        rgb(0x00, 0x00, 0x00), // 0: black
        rgb(0xFF, 0xFF, 0xFF), // 1: white
        rgb(0x88, 0x39, 0x32), // 2: red
        rgb(0x67, 0xB6, 0xBD), // 3: cyan
        rgb(0x8B, 0x3F, 0x96), // 4: purple
        rgb(0x55, 0xA0, 0x49), // 5: green
        rgb(0x40, 0x31, 0x8D), // 6: blue
        rgb(0xBF, 0xCE, 0x72), // 7: yellow
        rgb(0x8B, 0x54, 0x29), // 8: orange
        rgb(0x57, 0x42, 0x00), // 9: brown
        rgb(0xB8, 0x69, 0x62), // 10: light red
        rgb(0x50, 0x50, 0x50), // 11: dark grey
        rgb(0x78, 0x78, 0x78), // 12: medium grey
        rgb(0x94, 0xE0, 0x89), // 13: light green
        rgb(0x78, 0x68, 0xC0), // 14: light blue
        rgb(0x9F, 0x9F, 0x9F), // 15: light grey
    ];
    assert_eq!(p.colours, expected);
    assert_eq!(p.source, "Emu198x/crates/mos-vic-ii/src/palette.rs");
}

/// C64 community interpretations match the VICE palette files they cite
/// (`assets/vice/vice/data/C64/pepto-pal.vpl`, `…/colodore.vpl`) — full
/// tables, freezing the content-versioned names.
#[test]
fn c64_community_interpretations_match_vpl_files() {
    let m = machine("commodore-c64").expect("machine");

    let pepto = m.interpretation("pepto-v1").expect("pepto-v1");
    let pepto_expected: &[Rgb] = &[
        rgb(0x00, 0x00, 0x00), // 0: black
        rgb(0xFF, 0xFF, 0xFF), // 1: white
        rgb(0x68, 0x37, 0x2B), // 2: red
        rgb(0x70, 0xA4, 0xB2), // 3: cyan
        rgb(0x6F, 0x3D, 0x86), // 4: purple
        rgb(0x58, 0x8D, 0x43), // 5: green
        rgb(0x35, 0x28, 0x79), // 6: blue
        rgb(0xB8, 0xC7, 0x6F), // 7: yellow
        rgb(0x6F, 0x4F, 0x25), // 8: orange
        rgb(0x43, 0x39, 0x00), // 9: brown
        rgb(0x9A, 0x67, 0x59), // 10: light red
        rgb(0x44, 0x44, 0x44), // 11: dark grey
        rgb(0x6C, 0x6C, 0x6C), // 12: medium grey
        rgb(0x9A, 0xD2, 0x84), // 13: light green
        rgb(0x6C, 0x5E, 0xB5), // 14: light blue
        rgb(0x95, 0x95, 0x95), // 15: light grey
    ];
    assert_eq!(pepto.colours, pepto_expected);
    assert_eq!(pepto.source, "assets/vice/vice/data/C64/pepto-pal.vpl");

    let colodore = m.interpretation("colodore-v1").expect("colodore-v1");
    let colodore_expected: &[Rgb] = &[
        rgb(0x00, 0x00, 0x00), // 0: black
        rgb(0xFF, 0xFF, 0xFF), // 1: white
        rgb(0x96, 0x28, 0x2E), // 2: red
        rgb(0x5B, 0xD6, 0xCE), // 3: cyan
        rgb(0x9F, 0x2D, 0xAD), // 4: purple
        rgb(0x41, 0xB9, 0x36), // 5: green
        rgb(0x27, 0x24, 0xC4), // 6: blue
        rgb(0xEF, 0xF3, 0x47), // 7: yellow
        rgb(0x9F, 0x48, 0x15), // 8: orange
        rgb(0x5E, 0x35, 0x00), // 9: brown
        rgb(0xDA, 0x5F, 0x66), // 10: light red
        rgb(0x47, 0x47, 0x47), // 11: dark grey
        rgb(0x78, 0x78, 0x78), // 12: medium grey
        rgb(0x91, 0xFF, 0x84), // 13: light green
        rgb(0x68, 0x64, 0xFF), // 14: light blue
        rgb(0xAE, 0xAE, 0xAE), // 15: light grey
    ];
    assert_eq!(colodore.colours, colodore_expected);
    assert_eq!(colodore.source, "assets/vice/vice/data/C64/colodore.vpl");
}

/// Amiga OCS lores PAL is 320×256 with at most 5 bitplanes; hires halves
/// the pixel width and caps at 4 planes; the colour registers are 4 bits
/// per gun = a 4096-colour gamut
/// (*Amiga Hardware Reference Manual*, 3rd edition, Commodore-Amiga, Inc.).
#[test]
fn amiga_ocs_modes_and_gamut() {
    let m = machine("commodore-amiga-ocs").expect("machine");

    let lores_pal = m.mode("lores-pal").expect("mode");
    assert_eq!((lores_pal.paper_width, lores_pal.paper_height), (320, 256));
    assert_eq!(lores_pal.planes(), Some(5));
    assert_eq!(lores_pal.pixel_aspect, Ratio::SQUARE);
    assert!(lores_pal.cell.is_none());

    let lores_ntsc = m.mode("lores-ntsc").expect("mode");
    assert_eq!(
        (lores_ntsc.paper_width, lores_ntsc.paper_height),
        (320, 200)
    );

    let hires_pal = m.mode("hires-pal").expect("mode");
    assert_eq!((hires_pal.paper_width, hires_pal.paper_height), (640, 256));
    assert_eq!(hires_pal.planes(), Some(4));
    assert_eq!(hires_pal.pixel_aspect, Ratio::new(1, 2));

    assert_eq!(m.palette.gamut_size(), Some(4096));
    assert!(m.interpretation("emu198x-v1").is_none());
}

/// The pinned defaults: `emu198x-v1` on both fixed-palette machines, none
/// on the gamut machine.
#[test]
fn default_interpretations_pinned_to_emu198x_v1() {
    let pinned = |id: &str| machine(id).and_then(|m| m.default_interpretation);
    assert_eq!(pinned("sinclair-zx-spectrum"), Some("emu198x-v1"));
    assert_eq!(pinned("commodore-c64"), Some("emu198x-v1"));
    assert_eq!(pinned("commodore-amiga-ocs"), None);
    assert_eq!(pinned("no-such-machine"), None);
}

/// Ricoh RP2C02 KA-A002-B pp. 20–22 and NESdev PPU attribute tables.
#[test]
fn nes_nrom_tile_budget_and_sprite_limits() {
    let m = machine("nintendo-nes").expect("NES");
    let mode = m.mode("background").expect("background");
    let ConstraintRule::Tiles(t) = mode.constraint else {
        panic!("tile mode")
    };
    assert_eq!((mode.paper_width, mode.paper_height), (256, 240));
    assert_eq!(mode.pixel_aspect, Ratio::SQUARE);
    let cell = mode.cell.expect("palette region");
    assert_eq!((cell.width, cell.height, cell.free_colours), (16, 16, 3));
    assert_eq!(
        (t.width, t.height, t.tiles_per_bank, t.banks),
        (8, 8, 256, 2)
    );
    assert_eq!(t.pixels, PixelEncoding::PlanesPerTile { bits_per_pixel: 2 });
    assert!(!t.shared_tiles && !t.map_flips && t.sprite_flips);
    assert_eq!(t.map_entry_bytes, 1);
    assert_eq!(t.attributes, mediaspec198x::TileAttributes::Quadrants);
    assert_eq!(
        (
            t.background_palettes,
            t.sprite_palettes,
            t.colours_per_palette
        ),
        (4, 4, 4)
    );
    assert_eq!((t.background_prefix, t.sprite_prefix), ("bg", "sp"));
    assert_eq!(t.shared_indices, &[0]);
    assert_eq!((t.sprites_per_scanline, t.sprites_per_screen), (8, 64));
    let s = m.sprite("hardware").expect("sprites");
    assert_eq!(
        (s.width_step, s.height_step, s.max_width, s.max_height),
        (8, 8, Some(8), Some(16))
    );
    assert_eq!(s.pixels, t.pixels);
    assert_eq!(s.colour, SpriteColour::PalettePerSprite);
    assert_eq!(s.show_through, ShowThrough::TransparentZero);
    assert_eq!(s.layout, SpriteLayout::VerticalPairs);
}

/// RGB bytes from the Emu198x 2C02 ARGB table, in hardware index order.
#[test]
#[rustfmt::skip]
fn nes_emu198x_v1() {
    let p = machine("nintendo-nes").expect("NES").default_palette().expect("palette");
    assert_eq!(p.name,"emu198x-v1");
    assert_eq!(p.colours, &[
    rgb(0x66, 0x66, 0x66), rgb(0x00, 0x2A, 0x88), rgb(0x14, 0x12, 0xA7), rgb(0x3B, 0x00, 0xA4),
    rgb(0x5C, 0x00, 0x7E), rgb(0x6E, 0x00, 0x40), rgb(0x6C, 0x06, 0x00), rgb(0x56, 0x1D, 0x00),
    rgb(0x33, 0x35, 0x00), rgb(0x0B, 0x48, 0x00), rgb(0x00, 0x52, 0x00), rgb(0x00, 0x4F, 0x08),
    rgb(0x00, 0x40, 0x4D), rgb(0x00, 0x00, 0x00), rgb(0x00, 0x00, 0x00), rgb(0x00, 0x00, 0x00),
    rgb(0xAD, 0xAD, 0xAD), rgb(0x15, 0x5F, 0xD9), rgb(0x42, 0x40, 0xFF), rgb(0x75, 0x27, 0xFE),
    rgb(0xA0, 0x1A, 0xCC), rgb(0xB7, 0x1E, 0x7B), rgb(0xB5, 0x31, 0x20), rgb(0x99, 0x4E, 0x00),
    rgb(0x6B, 0x6D, 0x00), rgb(0x38, 0x87, 0x00), rgb(0x0C, 0x93, 0x00), rgb(0x00, 0x8F, 0x32),
    rgb(0x00, 0x7C, 0x8D), rgb(0x00, 0x00, 0x00), rgb(0x00, 0x00, 0x00), rgb(0x00, 0x00, 0x00),
    rgb(0xFF, 0xFE, 0xFF), rgb(0x64, 0xB0, 0xFF), rgb(0x92, 0x90, 0xFF), rgb(0xC6, 0x76, 0xFF),
    rgb(0xF3, 0x6A, 0xFF), rgb(0xFE, 0x6E, 0xCC), rgb(0xFE, 0x81, 0x70), rgb(0xEA, 0x9E, 0x22),
    rgb(0xBC, 0xBE, 0x00), rgb(0x88, 0xD8, 0x00), rgb(0x5C, 0xE4, 0x30), rgb(0x45, 0xE0, 0x82),
    rgb(0x48, 0xCD, 0xDE), rgb(0x4F, 0x4F, 0x4F), rgb(0x00, 0x00, 0x00), rgb(0x00, 0x00, 0x00),
    rgb(0xFF, 0xFE, 0xFF), rgb(0xC0, 0xDF, 0xFF), rgb(0xD3, 0xD2, 0xFF), rgb(0xE8, 0xC8, 0xFF),
    rgb(0xFB, 0xC2, 0xFF), rgb(0xFE, 0xC4, 0xEA), rgb(0xFE, 0xCC, 0xC5), rgb(0xF7, 0xD8, 0xA5),
    rgb(0xE4, 0xE5, 0x94), rgb(0xCF, 0xEF, 0x96), rgb(0xBD, 0xF4, 0xAB), rgb(0xB3, 0xF3, 0xCC),
    rgb(0xB5, 0xEB, 0xF2), rgb(0xB8, 0xB8, 0xB8), rgb(0x00, 0x00, 0x00), rgb(0x00, 0x00, 0x00),
    ]);
}

/// Software Reference Manual for the Sega Mark III (1986), Hardware
/// Reference Manual pp. 6–10 and 17.
#[test]
fn master_system_tiles_sprites_and_colours() {
    let m = machine("sega-master-system").expect("Master System");
    let mode = m.mode("background").expect("background");
    let ConstraintRule::Tiles(t) = mode.constraint else {
        panic!("tile mode")
    };
    assert_eq!((mode.paper_width, mode.paper_height), (256, 192));
    let cell = mode.cell.expect("palette region");
    assert_eq!((cell.width, cell.height, cell.free_colours), (8, 8, 16));
    assert_eq!(t.pixels, PixelEncoding::PlanesPerRow { bits_per_pixel: 4 });
    assert_eq!((t.tiles_per_bank, t.banks, t.sprite_tiles), (448, 1, 256));
    assert!(t.shared_tiles && t.map_flips && !t.sprite_flips);
    assert_eq!(t.map_entry_bytes, 2);
    assert_eq!(t.attributes, mediaspec198x::TileAttributes::InEntry);
    assert_eq!((t.background_palettes, t.colours_per_palette), (2, 16));
    assert_eq!(
        (t.sprite_palettes, t.sprite_background_palette),
        (0, Some(1))
    );
    assert_eq!((t.sprites_per_scanline, t.sprites_per_screen), (8, 64));
    let s = m.sprite("hardware").expect("sprites");
    assert_eq!((s.max_width, s.max_height), (Some(8), Some(16)));
    assert_eq!(s.colour, SpriteColour::FixedPalette);
    let p = m.default_palette().expect("palette");
    assert_eq!(p.colours.len(), 64);
    for (code, colour) in [
        (0x00, rgb(0, 0, 0)),
        (0x01, rgb(85, 0, 0)),
        (0x08, rgb(0, 170, 0)),
        (0x30, rgb(0, 0, 255)),
        (0x3f, rgb(255, 255, 255)),
    ] {
        assert_eq!(p.colours[code], colour);
    }
}
