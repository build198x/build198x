//! Convert a set of images into native background and sprite tiles.
//! Declared palettes and machine profiles determine how each region maps to
//! hardware colour indices. Format198x encodes the resulting indexed data.

mod assets;
mod decode;
mod native;
mod palettes;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write};

use image::RgbaImage;

pub use assets::{
    Asset, AssetConversion, AssetKind, BlockReport, SpriteCell, SpriteReport, SpriteSheetReport,
};
pub use decode::NativeTiles;
use mediaspec198x::{ConstraintRule, Rgb};

use native::Layout;
use palettes::{PaletteSet, Palettes};

/// One tile project using a machine's pinned RGB interpretation.
pub struct Project<'a> {
    /// Machine identifier from mediaspec198x.
    pub machine: &'a str,
    /// Output stem for the shared files.
    pub name: &'a str,
    /// Source name to use in palette diagnostics.
    pub palette_name: &'a str,
    /// Contents of the declared palettes file.
    pub palettes: &'a str,
    /// Images in input order. Fonts are allocated before screens.
    pub inputs: &'a [Input<'a>],
}

/// A decoded source image and its role in the shared tile bank.
pub struct Input<'a> {
    /// Source name for diagnostics and the report.
    pub source: &'a str,
    /// Source pixels under the profile's default RGB interpretation.
    pub pixels: &'a RgbaImage,
    /// How to interpret the image.
    pub kind: InputKind<'a>,
}

/// Supported background inputs.
#[derive(Clone, Copy)]
pub enum InputKind<'a> {
    /// One character per tile, in reading order.
    Font(&'a str),
    /// A complete screen with the given output stem.
    Screen(&'a str),
}

/// One native or assembler output from the project.
#[derive(Debug, PartialEq, Eq)]
pub struct Output {
    /// File name, without a directory.
    pub name: String,
    /// Complete file contents.
    pub bytes: Vec<u8>,
}

/// The converted outputs and the choices made to produce them.
#[derive(Debug)]
pub struct Conversion {
    /// Files ready to write or pass to an assembler.
    pub outputs: Vec<Output>,
    /// Tile usage and palette choices.
    pub report: Report,
}

/// Project-level budget and palette decisions.
#[derive(Debug)]
pub struct Report {
    /// Machine identifier.
    pub machine: &'static str,
    /// Pinned RGB interpretation.
    pub interpretation: &'static str,
    /// Declared hardware colour numbers by palette slot.
    pub palettes: Vec<Vec<u8>>,
    /// Background tiles used, including the blank tile.
    pub background_tiles: usize,
    /// Maximum background tile count.
    pub background_capacity: u16,
    /// Per-input results in allocation order.
    pub inputs: Vec<InputReport>,
}

/// Allocation and palette decisions for one image.
#[derive(Debug)]
pub struct InputReport {
    /// Source image name.
    pub source: String,
    /// Whether the source is a font or screen.
    pub kind: &'static str,
    /// Tile cells read from this image.
    pub cells: usize,
    /// New tiles added to the shared bank.
    pub added: usize,
    /// Reused tiles, including uses of the blank tile.
    pub merged: usize,
    /// Selected palette for every region in reading order.
    pub regions: Vec<RegionPalette>,
}

/// Palette selection for an area of an image.
#[derive(Clone, Copy, Debug)]
pub struct RegionPalette {
    /// Pixel rectangle covered by the palette.
    pub region: Region,
    /// Zero-based background palette slot.
    pub palette: u8,
}

/// A pixel rectangle in the source.
#[derive(Clone, Copy, Debug)]
pub struct Region {
    /// Left edge in pixels.
    pub x: u32,
    /// Top edge in pixels.
    pub y: u32,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

/// Failure classes shared by the library and CLI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// An unsupported machine or invalid project option.
    Usage,
    /// A malformed declaration.
    Input,
    /// Well-formed artwork or palettes cannot fit a hardware constraint.
    Build,
}

/// The nearest declared colour, when a refused pixel has a colour mismatch.
#[derive(Clone, Copy, Debug)]
pub struct NearestColour {
    /// Background palette slot.
    pub palette: u8,
    /// Hardware colour number.
    pub colour: u8,
    /// Colour under the project's RGB interpretation.
    pub rgb: Rgb,
}

/// A conversion refusal with source coordinates when applicable.
#[derive(Debug)]
pub struct Refusal {
    /// Failure class.
    pub kind: ErrorKind,
    /// Image or palette declaration involved.
    pub source: String,
    /// Why conversion stopped.
    pub reason: String,
    /// Pixel coordinates in the source image.
    pub pixel: Option<(u32, u32)>,
    /// Palette region or tile cell involved.
    pub region: Option<Region>,
    /// Suggested declared colour for a refused pixel.
    pub nearest: Option<NearestColour>,
}

impl Refusal {
    fn new(kind: ErrorKind, source: &str, reason: impl Into<String>) -> Self {
        Self {
            kind,
            source: source.into(),
            reason: reason.into(),
            pixel: None,
            region: None,
            nearest: None,
        }
    }

    fn at(mut self, x: u32, y: u32, region: Region) -> Self {
        self.pixel = Some((x, y));
        self.region = Some(region);
        self
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.source)?;
        if let Some((x, y)) = self.pixel {
            write!(f, " at pixel ({x}, {y})")?;
        }
        write!(f, ": {}", self.reason)?;
        if let Some(nearest) = self.nearest {
            write!(
                f,
                " (nearest declared colour ${:02X}, palette {})",
                nearest.colour, nearest.palette
            )?;
        }
        Ok(())
    }
}

impl std::error::Error for Refusal {}

#[derive(Clone, Copy)]
struct Profile {
    id: &'static str,
    interpretation: &'static str,
    colours: &'static [Rgb],
    screen_size: (u32, u32),
    tile_size: (u32, u32),
    region_size: (u32, u32),
    background_palettes: u8,
    sprite_palettes: u8,
    colours_per_palette: u8,
    shared_indices: &'static [u8],
    background_prefix: &'static str,
    sprite_prefix: &'static str,
    capacity: u16,
    banks: u8,
    flips: bool,
    layout: Layout,
    sprite_rules: Option<assets::SpriteRules>,
}

impl Profile {
    fn for_machine(id: &str) -> Option<Self> {
        let machine = &mediaspec198x::nintendo_nes::MACHINE;
        if id != machine.id {
            return None;
        }
        let mode = machine.modes.first()?;
        let ConstraintRule::Tiles(tiles) = mode.constraint else {
            return None;
        };
        let region = mode.cell?;
        let palette = machine.default_palette()?;
        Some(Self {
            id: machine.id,
            interpretation: palette.name,
            colours: palette.colours,
            screen_size: (mode.paper_width.into(), mode.paper_height.into()),
            tile_size: (tiles.width.into(), tiles.height.into()),
            region_size: (region.width.into(), region.height.into()),
            background_palettes: tiles.background_palettes,
            sprite_palettes: tiles.sprite_palettes,
            colours_per_palette: tiles.colours_per_palette,
            shared_indices: tiles.shared_indices,
            background_prefix: tiles.background_prefix,
            sprite_prefix: tiles.sprite_prefix,
            capacity: tiles.tiles_per_bank,
            banks: tiles.banks,
            flips: tiles.map_flips,
            layout: Layout::from_profile(tiles)?,
            sprite_rules: machine
                .sprite("hardware")
                .filter(|_| !tiles.shared_tiles && tiles.banks == 2)
                .map(|profile| assets::SpriteRules {
                    profile,
                    flips: tiles.sprite_flips,
                    per_scanline: tiles.sprites_per_scanline,
                    per_screen: tiles.sprites_per_screen,
                }),
        })
    }
}

/// Convert a project in memory. No files are read or written.
///
/// # Errors
///
/// Returns a [Refusal] for an unsupported project option, an invalid
/// declaration, or art that cannot fit the declared palettes or tile budget.
pub fn convert(project: &Project<'_>) -> Result<Conversion, Refusal> {
    convert_with_assets(project, &[], (8, 8)).map(|result| result.conversion)
}

/// Convert a project that also has block or sprite sheets.
///
/// Sprite dimensions are in pixels and apply to every sprite sheet.
///
/// # Errors
///
/// Returns a [Refusal] if any input or option is invalid or the art exceeds
/// the machine's palette or tile limits.
pub fn convert_with_assets(
    project: &Project<'_>,
    assets: &[Asset<'_>],
    sprite_size: (u32, u32),
) -> Result<AssetConversion, Refusal> {
    let profile = Profile::for_machine(project.machine).ok_or_else(|| {
        Refusal::new(
            ErrorKind::Usage,
            project.machine,
            "unsupported tile machine",
        )
    })?;
    convert_with_profile(project, &profile, assets, sprite_size)
}

fn convert_with_profile(
    project: &Project<'_>,
    profile: &Profile,
    assets: &[Asset<'_>],
    sprite_size: (u32, u32),
) -> Result<AssetConversion, Refusal> {
    validate_project(project, assets)?;
    let palettes = Palettes::parse(project.palette_name, project.palettes, profile)?;
    let mut bank = Bank::new(profile.tile_size, profile.capacity, 1, profile.flips);
    bank.add(vec![
        0;
        (profile.tile_size.0 * profile.tile_size.1) as usize
    ]);
    let mut glyphs = String::new();
    let mut characters = BTreeSet::new();
    let mut outputs = Vec::new();
    let mut input_reports = Vec::new();

    // Stable font indices when the screen art changes. Each kind keeps its
    // order from the project, then allocates tile cells in reading order.
    let (fonts, screens): (Vec<_>, Vec<_>) = project
        .inputs
        .iter()
        .partition(|input| matches!(input.kind, InputKind::Font(_)));
    for input in fonts.into_iter().chain(screens) {
        let before = bank.cells.len();
        let region_size = input_region(input, profile)?;
        let (map, regions) = index_image(
            input.source,
            input.pixels,
            &palettes.background(),
            &mut bank,
            region_size,
            matches!(input.kind, InputKind::Font(_)),
        )?;
        let kind = match input.kind {
            InputKind::Font(chars) => {
                for (ch, entry) in chars.chars().zip(&map) {
                    if !characters.insert(ch) {
                        return Err(Refusal::new(
                            ErrorKind::Usage,
                            input.source,
                            format!("glyph {ch:?} declared more than once"),
                        ));
                    }
                    let symbol = glyph_symbol(ch);
                    write_line(&mut glyphs, format_args!("{symbol} = {}", entry.tile));
                }
                "font"
            }
            InputKind::Screen(name) => {
                let data = profile
                    .layout
                    .map(&map, &regions)
                    .map_err(|error| Refusal::new(ErrorKind::Build, input.source, error))?;
                outputs.push(output(name, "nam", data));
                "screen"
            }
        };
        let added = bank.cells.len() - before;
        input_reports.push(InputReport {
            source: input.source.into(),
            kind,
            cells: map.len(),
            added,
            merged: map.len() - added,
            regions,
        });
    }

    let mut blocks = Vec::new();
    for asset in assets {
        if let AssetKind::Blocks { name, size } = asset.kind {
            let (file, report, block) = assets::blocks(
                asset,
                name,
                size,
                profile,
                &palettes.background(),
                &mut bank,
            )?;
            let symbol = assets::block_symbol(name);
            for index in 0..block.blocks {
                write_line(&mut glyphs, format_args!("{symbol}_{index} = {index}"));
            }
            let (width, height) = block.size;
            for (label, value) in [
                ("COUNT", block.blocks),
                ("WIDTH", width as usize),
                ("HEIGHT", height as usize),
                ("RECORDS_PER_BLOCK", block.records_per_block),
            ] {
                write_line(&mut glyphs, format_args!("{symbol}_{label} = {value}"));
            }
            outputs.push(file);
            input_reports.push(report);
            blocks.push(block);
        }
    }

    let sprites = assets::sprites(assets, profile, palettes.sprites(), sprite_size)?;
    let chr = profile
        .layout
        .patterns(&bank.cells, &sprites.cells, profile.capacity, profile.banks)
        .map_err(|error| Refusal::new(ErrorKind::Build, project.name, error))?;
    let pal = profile
        .layout
        .palettes(&palettes.codes)
        .map_err(|error| Refusal::new(ErrorKind::Build, project.palette_name, error))?;
    write_line(
        &mut glyphs,
        format_args!("BG_TILE_COUNT = {}", bank.cells.len()),
    );
    let sprite_tiles = sprites
        .report
        .as_ref()
        .map_or(0, |report| report.tiles_used);
    write_line(
        &mut glyphs,
        format_args!("SPRITE_TILE_COUNT = {sprite_tiles}"),
    );
    outputs.extend([
        output(project.name, "chr", chr),
        output(project.name, "pal", pal),
        output(project.name, "inc", glyphs.into_bytes()),
    ]);
    Ok(AssetConversion {
        conversion: Conversion {
            outputs,
            report: Report {
                machine: profile.id,
                interpretation: profile.interpretation,
                palettes: palettes.codes,
                background_tiles: bank.cells.len(),
                background_capacity: profile.capacity,
                inputs: input_reports,
            },
        },
        blocks,
        sprites: sprites.report,
    })
}

fn input_region(input: &Input<'_>, profile: &Profile) -> Result<(u32, u32), Refusal> {
    let (width, height) = input.pixels.dimensions();
    let (tw, th) = profile.tile_size;
    match input.kind {
        InputKind::Font(chars) => {
            if width == 0
                || height == 0
                || !width.is_multiple_of(tw)
                || !height.is_multiple_of(th)
                || u64::from(width / tw) * u64::from(height / th) != chars.chars().count() as u64
            {
                return Err(Refusal::new(
                    ErrorKind::Build,
                    input.source,
                    format!("font needs one {tw}x{th} tile per declared character"),
                ));
            }
            Ok(profile.tile_size)
        }
        InputKind::Screen(_) => {
            if (width, height) != profile.screen_size {
                let (w, h) = profile.screen_size;
                return Err(Refusal::new(
                    ErrorKind::Build,
                    input.source,
                    format!("expected a {w}x{h} screen, got {width}x{height}"),
                ));
            }
            Ok(profile.region_size)
        }
    }
}

fn validate_project(project: &Project<'_>, assets: &[Asset<'_>]) -> Result<(), Refusal> {
    let valid_name = |name: &str| {
        !name.is_empty()
            && !name.ends_with(['.', ' '])
            && !name
                .chars()
                .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
    };
    if !valid_name(project.name) || (project.inputs.is_empty() && assets.is_empty()) {
        return Err(Refusal::new(
            ErrorKind::Usage,
            project.name,
            "project needs a plain output name and at least one image",
        ));
    }
    let mut names = BTreeSet::new();
    for input in project.inputs {
        if let InputKind::Screen(name) = input.kind
            && (!valid_name(name) || !names.insert(name.to_lowercase()))
        {
            return Err(Refusal::new(
                ErrorKind::Usage,
                input.source,
                format!("invalid or duplicate screen output name {name:?}"),
            ));
        }
    }
    let mut block_names = BTreeSet::new();
    for asset in assets {
        if let AssetKind::Blocks { name, .. } = asset.kind
            && (!valid_name(name) || !block_names.insert(name.to_lowercase()))
        {
            return Err(Refusal::new(
                ErrorKind::Usage,
                asset.source,
                format!("invalid or duplicate block output name {name:?}"),
            ));
        }
    }
    Ok(())
}

fn glyph_symbol(ch: char) -> String {
    match ch {
        'a'..='z' | 'A'..='Z' | '0'..='9' => format!("GLYPH_{ch}"),
        ' ' => "GLYPH_SPACE".into(),
        _ => format!("GLYPH_U{:04X}", u32::from(ch)),
    }
}

fn output(stem: &str, ext: &str, bytes: Vec<u8>) -> Output {
    Output {
        name: format!("{stem}.{ext}"),
        bytes,
    }
}

fn write_line(text: &mut String, args: fmt::Arguments<'_>) {
    text.write_fmt(args).expect("writing to a String succeeds");
    text.push('\n');
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    tile: u16,
    horizontal: bool,
    vertical: bool,
}

struct Bank {
    cell_size: (u32, u32),
    capacity: u16,
    tiles_per_cell: u16,
    flips: bool,
    cells: Vec<Vec<u8>>,
    entries: BTreeMap<Vec<u8>, Entry>,
}

impl Bank {
    fn new(cell_size: (u32, u32), capacity: u16, tiles_per_cell: u16, flips: bool) -> Self {
        Self {
            cell_size,
            capacity,
            tiles_per_cell,
            flips,
            cells: Vec::new(),
            entries: BTreeMap::new(),
        }
    }

    fn tiles_used(&self) -> usize {
        self.cells.len() * usize::from(self.tiles_per_cell)
    }

    fn find_or_add(&mut self, pixels: Vec<u8>, fixed_orientation: bool) -> Option<Entry> {
        let found = if self.flips && fixed_orientation {
            // Glyph symbols and block records carry bare tile numbers.
            self.cells
                .iter()
                .position(|tile| *tile == pixels)
                .map(|tile| Entry {
                    tile: tile as u16 * self.tiles_per_cell,
                    horizontal: false,
                    vertical: false,
                })
        } else {
            self.entries.get(&pixels).copied()
        };
        if found.is_some() {
            found
        } else if self.tiles_used() + usize::from(self.tiles_per_cell) > usize::from(self.capacity)
        {
            None
        } else {
            Some(self.add(pixels))
        }
    }

    fn add(&mut self, pixels: Vec<u8>) -> Entry {
        let tile = self.tiles_used() as u16;
        let entry = Entry {
            tile,
            horizontal: false,
            vertical: false,
        };
        self.entries.entry(pixels.clone()).or_insert(entry);
        if self.flips {
            let (width, height) = self.cell_size;
            for (horizontal, vertical) in [(true, false), (false, true), (true, true)] {
                let flipped = (0..height)
                    .flat_map(|y| {
                        let pixels = &pixels;
                        (0..width).map(move |x| {
                            let x = if horizontal { width - 1 - x } else { x };
                            let y = if vertical { height - 1 - y } else { y };
                            pixels[(y * width + x) as usize]
                        })
                    })
                    .collect();
                self.entries.entry(flipped).or_insert(Entry {
                    tile,
                    horizontal,
                    vertical,
                });
            }
        }
        self.cells.push(pixels);
        entry
    }
}

fn index_image(
    source: &str,
    image: &RgbaImage,
    palettes: &PaletteSet<'_>,
    bank: &mut Bank,
    (rw, rh): (u32, u32),
    fixed_orientation: bool,
) -> Result<(Vec<Entry>, Vec<RegionPalette>), Refusal> {
    let (width, height) = image.dimensions();
    let (tw, th) = bank.cell_size;
    let mut regions = Vec::new();
    for y in (0..height).step_by(rh as usize) {
        for x in (0..width).step_by(rw as usize) {
            let region = Region {
                x,
                y,
                width: rw.min(width - x),
                height: rh.min(height - y),
            };
            regions.push(RegionPalette {
                region,
                palette: palettes.choose(source, image, region)?,
            });
        }
    }
    let mut map = Vec::new();
    for y in (0..height).step_by(th as usize) {
        for x in (0..width).step_by(tw as usize) {
            let index = (y / rh) * width.div_ceil(rw) + x / rw;
            let palette = regions[index as usize].palette;
            let pixels = palettes.index_tile(
                image,
                palette,
                Region {
                    x,
                    y,
                    width: tw,
                    height: th,
                },
            );
            let entry = bank.find_or_add(pixels, fixed_orientation).ok_or_else(|| {
                Refusal::new(
                    ErrorKind::Build,
                    source,
                    format!("background tile budget exceeded ({} tiles)", bank.capacity),
                )
                .at(
                    x,
                    y,
                    Region {
                        x,
                        y,
                        width: tw,
                        height: th,
                    },
                )
            })?;
            map.push(entry);
        }
    }
    Ok((map, regions))
}

#[cfg(test)]
mod tests {
    use super::*;
    use format198x_sega_master_system_tiles::{MapEntry, decode_tile};
    use image::Rgba;

    // Mode 4, 256x192, one palette per tile and two bitplanes more than NES.
    // The test uses the regular 2-bit-per-channel Master System CRAM values.
    const fn sms_colours() -> [Rgb; 64] {
        let mut colours = [mediaspec198x::rgb(0, 0, 0); 64];
        let mut i = 0;
        while i < 64 {
            colours[i] = mediaspec198x::rgb(
                (i as u8 & 3) * 85,
                (i as u8 >> 2 & 3) * 85,
                (i as u8 >> 4) * 85,
            );
            i += 1;
        }
        colours
    }

    const SMS: Profile = Profile {
        id: "sega-master-system",
        interpretation: "fixture-cram",
        colours: &sms_colours(),
        screen_size: (256, 192),
        tile_size: (8, 8),
        region_size: (8, 8),
        background_palettes: 2,
        sprite_palettes: 0,
        colours_per_palette: 16,
        shared_indices: &[],
        background_prefix: "bg",
        sprite_prefix: "sp",
        capacity: 448,
        banks: 1,
        flips: true,
        layout: Layout::MasterSystem,
        sprite_rules: None,
    };

    #[test]
    fn mode4_encodes_four_planes_and_reuses_both_flips_with_a_different_palette() {
        let rgb = |code: usize| {
            let c = SMS.colours[code];
            Rgba([c.r, c.g, c.b, 255])
        };
        let mut screen = RgbaImage::from_pixel(256, 192, rgb(0));
        screen.put_pixel(0, 1, rgb(15));
        for y in 0..8 {
            for x in 8..16 {
                screen.put_pixel(x, y, rgb(32));
            }
        }
        screen.put_pixel(15, 6, rgb(47));
        let inputs = [Input {
            source: "mode4.png",
            pixels: &screen,
            kind: InputKind::Screen("mode4"),
        }];
        let project = Project {
            machine: SMS.id,
            name: "mode4",
            palette_name: "mode4.palettes",
            palettes: "bg0 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15\n\
                       bg1 32 33 34 35 36 37 38 39 40 41 42 43 44 45 46 47",
            inputs: &inputs,
        };
        let result = convert_with_profile(&project, &SMS, &[], (8, 8))
            .expect("convert Mode 4")
            .conversion;
        let patterns = &result
            .outputs
            .iter()
            .find(|file| file.name == "mode4.chr")
            .expect("patterns")
            .bytes;
        let map = &result
            .outputs
            .iter()
            .find(|file| file.name == "mode4.nam")
            .expect("map")
            .bytes;
        assert_eq!(result.report.background_tiles, 2);
        assert_eq!(result.report.inputs[0].regions[1].palette, 1);
        assert_eq!(map.len(), 32 * 24 * 2);
        assert_eq!(&map[..6], &[1, 0, 1, 0x0e, 0, 0]);
        let second = MapEntry::decode([map[2], map[3]]);
        assert!(second.flip_horizontal && second.flip_vertical && second.second_palette);
        assert_eq!(&patterns[36..40], &[0x80; 4]);
        let tile = decode_tile(patterns[32..64].try_into().expect("one 4-bpp tile"));
        assert_eq!(tile[1][0], 15);
        assert_eq!(
            convert(&project)
                .expect_err("CLI profile must stay gated")
                .kind,
            ErrorKind::Usage
        );
    }
}
