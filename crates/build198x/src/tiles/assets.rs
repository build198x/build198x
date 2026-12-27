//! Block and sprite sheet inputs and sprite placement information.

use std::fmt::Write as _;

use image::RgbaImage;
use mediaspec198x::{ShowThrough, SpriteColour, SpriteLayout, SpriteProfile};

use super::palettes::PaletteSet;
use super::{
    Bank, Conversion, ErrorKind, InputReport, Output, Profile, Refusal, Region, index_image, output,
};

/// A decoded block or sprite sheet in a tile project.
pub struct Asset<'a> {
    /// Image name for diagnostics and the report.
    pub source: &'a str,
    /// Sheet pixels under the profile's default RGB interpretation.
    pub pixels: &'a RgbaImage,
    /// How to interpret the sheet.
    pub kind: AssetKind<'a>,
}

/// Which hardware objects a sheet contains.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum AssetKind<'a> {
    /// Background blocks and the geometry of their logical groups.
    Blocks {
        /// Stem of the native block record file.
        name: &'a str,
        /// Logical width and height in pixels. None uses one palette region.
        size: Option<(u32, u32)>,
    },
    /// Hardware sprites, using one project-wide sprite size.
    Sprites,
    /// A mask of the tiles that stand in front of sprites. White marks a tile
    /// and black or transparent leaves it, one colour to a tile.
    Front {
        /// Output stem of the screen it applies to.
        screen: &'a str,
    },
    /// A mask of the regions drawn in another palette's colours but shown in
    /// this one, for art that changes palette while the program runs.
    Recolour {
        /// Output stem of the screen it applies to.
        screen: &'a str,
        /// Zero-based background palette slot to show.
        palette: u8,
    },
}

/// Tiles and sprite placements ready for an assembler or editor.
#[derive(Debug)]
pub struct AssetConversion {
    /// The normal native files and background report.
    pub conversion: Conversion,
    /// Record geometry for each block sheet.
    pub blocks: Vec<BlockReport>,
    /// Sprite placement information, present when sprites were converted.
    pub sprites: Option<SpriteReport>,
}

/// How a block sheet groups native records into logical blocks.
#[derive(Debug)]
pub struct BlockReport {
    /// Stem of the .blk output and its assembler symbols.
    pub name: String,
    /// Logical width and height in pixels.
    pub size: (u32, u32),
    /// Width and height of one native record in pixels.
    pub record_size: (u32, u32),
    /// Number of logical blocks.
    pub blocks: usize,
    /// Number of native records per logical block.
    pub records_per_block: usize,
}

/// How a project uses the hardware's sprite pattern table.
#[derive(Debug)]
pub struct SpriteReport {
    /// Cell width and height in pixels.
    pub cell_size: (u32, u32),
    /// Zero-based bank holding the sprite patterns.
    pub pattern_bank: u8,
    /// Number of 8×8 tiles stored.
    pub tiles_used: usize,
    /// Number of 8×8 tiles the bank can hold.
    pub tile_capacity: u16,
    /// Hardware limit on simultaneously displayed sprites on a scanline.
    pub per_scanline: u8,
    /// Hardware limit on simultaneously displayed sprites per screen.
    pub per_screen: u8,
    /// Sprite cells in input and reading order.
    pub sheets: Vec<SpriteSheetReport>,
}

/// Sprite allocation and placement for one sheet.
#[derive(Debug)]
pub struct SpriteSheetReport {
    /// Image name.
    pub source: String,
    /// Number of new pattern tiles stored from this sheet.
    pub added_tiles: usize,
    /// Number of pattern tiles saved by exact or flipped matches.
    pub merged_tiles: usize,
    /// How to draw each sprite cell.
    pub cells: Vec<SpriteCell>,
}

/// The tile, palette and flip flags needed to draw one cell.
#[derive(Debug)]
pub struct SpriteCell {
    /// Cell rectangle in the source sheet.
    pub region: Region,
    /// Index of the first 8×8 tile within the sprite bank.
    pub tile: u16,
    /// Zero-based sprite palette slot.
    pub palette: u8,
    /// Flip horizontally when drawing this cell.
    pub flip_horizontal: bool,
    /// Flip vertically when drawing this cell.
    pub flip_vertical: bool,
}

#[derive(Clone, Copy)]
pub(super) struct SpriteRules {
    pub(super) profile: &'static SpriteProfile,
    pub(super) flips: bool,
    pub(super) per_scanline: u8,
    pub(super) per_screen: u8,
}

pub(super) fn sprites(
    inputs: &[Asset<'_>],
    profile: &Profile,
    palettes: PaletteSet<'_>,
    size: (u32, u32),
) -> Result<SpriteConversion, Refusal> {
    let mut sheets = inputs
        .iter()
        .filter(|sheet| matches!(sheet.kind, AssetKind::Sprites));
    let Some(first) = sheets.next() else {
        return Ok(SpriteConversion::default());
    };
    let (sw, sh) = size;
    let rules = profile
        .sprite_rules
        .filter(|rules| {
            let spec = rules.profile;
            let (tw, th) = profile.tile_size;
            spec.layout == SpriteLayout::VerticalPairs
                && matches!(
                    spec.colour,
                    SpriteColour::PalettePerSprite | SpriteColour::FixedPalette
                )
                && spec.show_through == ShowThrough::TransparentZero
                && sw == tw
                && sh > 0
                && sh.is_multiple_of(th)
                && sw.is_multiple_of(spec.width_step.into())
                && sh.is_multiple_of(spec.height_step.into())
                && spec.max_width.is_none_or(|limit| sw <= u32::from(limit))
                && spec.max_height.is_none_or(|limit| sh <= u32::from(limit))
        })
        .ok_or_else(|| {
            Refusal::new(
                ErrorKind::Usage,
                first.source,
                format!("unsupported sprite size {sw}x{sh} for {}", profile.id),
            )
        })?;
    let tiles_per_cell = (sh / profile.tile_size.1) as u16;
    let mut bank = Bank::new(size, profile.sprite_tiles, tiles_per_cell, rules.flips);
    let sheets = std::iter::once(first)
        .chain(sheets)
        .map(|sheet| sprite_sheet(sheet, &palettes, &mut bank))
        .collect::<Result<Vec<_>, _>>()?;
    let report = SpriteReport {
        cell_size: size,
        pattern_bank: 1,
        tiles_used: bank.tiles_used(),
        tile_capacity: bank.capacity,
        per_scanline: rules.per_scanline,
        per_screen: rules.per_screen,
        sheets,
    };
    Ok(SpriteConversion {
        cells: bank.cells,
        report: Some(report),
    })
}

#[derive(Default)]
pub(super) struct SpriteConversion {
    pub(super) cells: Vec<Vec<u8>>,
    pub(super) report: Option<SpriteReport>,
}

fn sprite_sheet(
    sheet: &Asset<'_>,
    palettes: &PaletteSet<'_>,
    bank: &mut Bank,
) -> Result<SpriteSheetReport, Refusal> {
    let (sw, sh) = bank.cell_size;
    let (width, height) = sheet.pixels.dimensions();
    if width == 0 || height == 0 || !width.is_multiple_of(sw) || !height.is_multiple_of(sh) {
        return Err(Refusal::new(
            ErrorKind::Build,
            sheet.source,
            format!("sprite sheet {width}x{height} must be a grid of {sw}x{sh} cells"),
        ));
    }

    let before = bank.tiles_used();
    let mut cells = Vec::new();
    for y in (0..height).step_by(sh as usize) {
        for x in (0..width).step_by(sw as usize) {
            let region = Region {
                x,
                y,
                width: sw,
                height: sh,
            };
            let palette = palettes.choose(sheet.source, sheet.pixels, region, None)?;
            let indices = palettes.index_tile(sheet.pixels, palette, region);
            let entry = bank.find_or_add(indices, false).ok_or_else(|| {
                Refusal::new(
                    ErrorKind::Build,
                    sheet.source,
                    format!("sprite tile budget exceeded ({} tiles)", bank.capacity),
                )
                .at(x, y, region)
            })?;
            cells.push(SpriteCell {
                region,
                tile: entry.tile,
                palette,
                flip_horizontal: entry.horizontal,
                flip_vertical: entry.vertical,
            });
        }
    }
    let added_tiles = bank.tiles_used() - before;
    Ok(SpriteSheetReport {
        source: sheet.source.into(),
        merged_tiles: cells.len() * usize::from(bank.tiles_per_cell) - added_tiles,
        cells,
        added_tiles,
    })
}

pub(super) fn blocks(
    sheet: &Asset<'_>,
    name: &str,
    size: Option<(u32, u32)>,
    profile: &Profile,
    palettes: &PaletteSet<'_>,
    bank: &mut Bank,
) -> Result<(Output, InputReport, BlockReport), Refusal> {
    let (rw, rh) = profile.region_size;
    let (bw, bh) = size.unwrap_or(profile.region_size);
    if bw == 0 || bh == 0 || !bw.is_multiple_of(rw) || !bh.is_multiple_of(rh) {
        return Err(Refusal::new(
            ErrorKind::Usage,
            sheet.source,
            format!("block size {bw}x{bh} must be a positive multiple of {rw}x{rh}"),
        ));
    }
    let (width, height) = sheet.pixels.dimensions();
    if width == 0 || height == 0 || !width.is_multiple_of(bw) || !height.is_multiple_of(bh) {
        return Err(Refusal::new(
            ErrorKind::Build,
            sheet.source,
            format!("block sheet {width}x{height} must be a grid of {bw}x{bh} blocks"),
        ));
    }
    let before = bank.tiles_used();
    let (map, regions) = index_image(
        sheet.source,
        sheet.pixels,
        palettes,
        bank,
        (rw, rh),
        false,
        &[],
    )?;

    // Allocate tile numbers in image order. Emit the constituent records
    // grouped by logical block, without changing the native record layout.
    let blocks_across = (width / bw) as usize;
    let blocks_down = (height / bh) as usize;
    let records_across = (bw / rw) as usize;
    let records_down = (bh / rh) as usize;
    let record_columns = blocks_across * records_across;
    let mut ordered = Vec::with_capacity(regions.len());
    for by in 0..blocks_down {
        for bx in 0..blocks_across {
            for row in 0..records_down {
                let start = (by * records_down + row) * record_columns + bx * records_across;
                ordered.extend_from_slice(&regions[start..start + records_across]);
            }
        }
    }
    let bytes = profile
        .layout
        .blocks(&map, &ordered, width / profile.tile_size.0)
        .map_err(|error| Refusal::new(ErrorKind::Build, sheet.source, error))?;
    let added = bank.tiles_used() - before;
    Ok((
        output(name, "blk", bytes),
        InputReport {
            source: sheet.source.into(),
            kind: "blocks",
            cells: map.len(),
            added,
            merged: map.len() - added,
            regions,
        },
        BlockReport {
            name: name.into(),
            size: (bw, bh),
            record_size: (rw, rh),
            blocks: blocks_across * blocks_down,
            records_per_block: records_across * records_down,
        },
    ))
}

/// Read a mask with one mark for every `cell` of a screen.
pub(super) fn mask(
    sheet: &Asset<'_>,
    profile: &Profile,
    (cw, ch): (u32, u32),
) -> Result<Vec<bool>, Refusal> {
    let (width, height) = sheet.pixels.dimensions();
    if (width, height) != profile.screen_size {
        let (w, h) = profile.screen_size;
        return Err(Refusal::new(
            ErrorKind::Build,
            sheet.source,
            format!("expected a {w}x{h} mask, got {width}x{height}"),
        ));
    }
    let mut marks = Vec::new();
    for top in (0..height).step_by(ch as usize) {
        for left in (0..width).step_by(cw as usize) {
            let region = Region {
                x: left,
                y: top,
                width: cw,
                height: ch,
            };
            let mut cell = None;
            for y in top..top + ch {
                for x in left..left + cw {
                    let marked = match sheet.pixels.get_pixel(x, y).0 {
                        [255, 255, 255, 255] => true,
                        [0, 0, 0, 255] | [_, _, _, 0] => false,
                        _ => {
                            return Err(Refusal::new(
                                ErrorKind::Build,
                                sheet.source,
                                "mask pixels must be white, black or transparent",
                            )
                            .at(x, y, region));
                        }
                    };
                    if *cell.get_or_insert(marked) != marked {
                        return Err(Refusal::new(
                            ErrorKind::Build,
                            sheet.source,
                            format!("each {cw}x{ch} cell of a mask must be one colour"),
                        )
                        .at(x, y, region));
                    }
                }
            }
            marks.push(cell == Some(true));
        }
    }
    Ok(marks)
}

pub(super) fn sheet_symbol(prefix: &str, stem: &str) -> String {
    let mut symbol = String::from(prefix);
    for byte in stem.bytes() {
        if byte.is_ascii_alphanumeric() {
            symbol.push(byte.to_ascii_uppercase() as char);
        } else {
            // Escape the underscore too, so names cannot collide with an escape.
            write!(symbol, "_{byte:02X}").expect("writing to a String succeeds");
        }
    }
    symbol
}
