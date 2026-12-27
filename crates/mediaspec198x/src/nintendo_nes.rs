//! Ricoh RP2C02, Standard development specification KA-A002-B,
//! pp. 20–22 (composition, control registers, memory map and character format).
//! See also NESdev Wiki, “PPU attribute tables” and “PPU palettes”.
//! The converter assigns one 4 KiB bank to each layer for NROM.

use crate::{
    CellGrid, ConstraintRule, MachineGraphics, NamedPalette, PaletteModel, PixelEncoding, Ratio,
    ScreenMode, ShowThrough, SpriteColour, SpriteLayout, SpriteProfile, TileAttributes,
    TileProfile, rgb,
};

const PIXELS: PixelEncoding = PixelEncoding::PlanesPerTile { bits_per_pixel: 2 };

const TILES: TileProfile = TileProfile {
    width: 8,
    height: 8,
    pixels: PIXELS,
    background_palettes: 4,
    sprite_palettes: 4,
    sprite_background_palette: None,
    colours_per_palette: 4,
    shared_indices: &[0],
    background_prefix: "bg",
    sprite_prefix: "sp",
    tiles_per_bank: 256,
    banks: 2,
    shared_tiles: false,
    sprite_tiles: 256,
    map_entry_bytes: 1,
    attributes: TileAttributes::Quadrants,
    map_flips: false,
    sprite_flips: true,
    sprites_per_scanline: 8,
    sprites_per_screen: 64,
};

const MODE: ScreenMode = ScreenMode {
    name: "background",
    paper_width: 256,
    paper_height: 240,
    pixel_aspect: Ratio::SQUARE,
    cell: Some(CellGrid {
        width: 16,
        height: 16,
        free_colours: 3,
    }),
    constraint: ConstraintRule::Tiles(&TILES),
    border: None,
};

const SPRITE: SpriteProfile = SpriteProfile {
    name: "hardware",
    mode: MODE.name,
    width_step: 8,
    height_step: 8,
    max_width: Some(8),
    max_height: Some(16),
    pixels: PIXELS,
    colour: SpriteColour::PalettePerSprite,
    show_through: ShowThrough::TransparentZero,
    layout: SpriteLayout::VerticalPairs,
    notes: "PPUCTRL selects one height for the whole screen. In 8×16 mode the low bit of the sprite number selects the pattern bank.",
};

#[rustfmt::skip]
const PALETTE: NamedPalette = NamedPalette {
    name: "emu198x-v1",
    source: "emu198x/ricoh-ppu-2c02, crates/emu198x-ricoh-ppu-2c02/src/palette.rs, PALETTE (RGB channels)",
    colours: &[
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
    ],
};

/// NTSC NES, using the converter's two-bank NROM allocation.
pub const MACHINE: MachineGraphics = MachineGraphics {
    id: "nintendo-nes",
    name: "Nintendo Entertainment System",
    modes: &[MODE],
    palette: PaletteModel::Fixed(&[PALETTE]),
    default_interpretation: Some(PALETTE.name),
    sprites: &[SPRITE],
    notes: "Palette slot zero repeats the backdrop in exported data. Sprite index zero is transparent. Excludes emphasis, greyscale, PAL colour differences and mapper bank switching.",
};
