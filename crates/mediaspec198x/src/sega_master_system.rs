//! Sega, *Software Reference Manual for the Sega Mark III* (1986): Hardware
//! Reference Manual pp. 6–10 (video RAM, colour, background, sprites,
//! priority and colour RAM) and p. 17 (register 6).
//! The profile assumes the manual's usual layout, with the screen map at
//! $3800 and the sprite attribute table at $3F00.

use crate::{
    CellGrid, ConstraintRule, MachineGraphics, NamedPalette, PaletteModel, PixelEncoding, Ratio,
    Rgb, ScreenMode, ShowThrough, SpriteColour, SpriteLayout, SpriteProfile, TileAttributes,
    TileProfile, rgb,
};

const PIXELS: PixelEncoding = PixelEncoding::PlanesPerRow { bits_per_pixel: 4 };

const TILES: TileProfile = TileProfile {
    width: 8,
    height: 8,
    pixels: PIXELS,
    background_palettes: 2,
    sprite_palettes: 0,
    sprite_background_palette: Some(1),
    colours_per_palette: 16,
    shared_indices: &[],
    background_prefix: "bg",
    sprite_prefix: "sp",
    tiles_per_bank: 448,
    banks: 1,
    shared_tiles: true,
    sprite_tiles: 256,
    map_entry_bytes: 2,
    attributes: TileAttributes::InEntry,
    map_flips: true,
    sprite_flips: false,
    sprites_per_scanline: 8,
    sprites_per_screen: 64,
};

const MODE: ScreenMode = ScreenMode {
    name: "background",
    paper_width: 256,
    paper_height: 192,
    pixel_aspect: Ratio::SQUARE,
    cell: Some(CellGrid {
        width: 8,
        height: 8,
        free_colours: 16,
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
    colour: SpriteColour::FixedPalette,
    show_through: ShowThrough::TransparentZero,
    layout: SpriteLayout::VerticalPairs,
    notes: "Register 1 selects one height for the whole screen. Register 6 selects which half of video RAM holds every sprite's tiles.",
};

/// Colour RAM holds `%00BBGGRR`. Each gun is off, 1/3, 2/3 or full.
const fn colours() -> [Rgb; 64] {
    let mut colours = [rgb(0, 0, 0); 64];
    let mut i = 0;
    while i < colours.len() {
        let value = i as u8;
        colours[i] = rgb(
            (value & 3) * 85,
            (value >> 2 & 3) * 85,
            (value >> 4 & 3) * 85,
        );
        i += 1;
    }
    colours
}

const PALETTE: NamedPalette = NamedPalette {
    name: "even-thirds",
    source: "Sega, Software Reference Manual for the Sega Mark III (1986), Hardware Reference Manual p. 10: intensities off, 1/3, 2/3 and 3/3",
    colours: &colours(),
};

/// Mode 4 at 192 lines, the mode Master System games use.
pub const MACHINE: MachineGraphics = MachineGraphics {
    id: "sega-master-system",
    name: "Sega Master System",
    modes: &[MODE],
    palette: PaletteModel::Fixed(&[PALETTE]),
    default_interpretation: Some(PALETTE.name),
    sprites: &[SPRITE],
    notes: "Colour numbers are colour RAM bytes. Consoles differ slightly in their output levels. Excludes the legacy TMS9918 modes, the 224- and 240-line modes, zoomed sprites and Game Gear colours.",
};
