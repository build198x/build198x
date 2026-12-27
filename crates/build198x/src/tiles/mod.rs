//! Convert a set of images into native background and sprite tiles.
//! Declared palettes and machine profiles determine how each region maps to
//! hardware colour indices. Format198x encodes the resulting indexed data.

mod assets;
mod decode;
mod native;
mod palettes;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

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
    shared_tiles: bool,
    sprite_tiles: u16,
    first_sprite_palette: u8,
    flips: bool,
    layout: Layout,
    sprite_rules: Option<assets::SpriteRules>,
}

impl Profile {
    fn for_machine(id: &str) -> Option<Self> {
        let machine = mediaspec198x::machine(id)?;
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
            shared_tiles: tiles.shared_tiles,
            sprite_tiles: tiles.sprite_tiles,
            first_sprite_palette: tiles
                .sprite_background_palette
                .unwrap_or(tiles.background_palettes),
            flips: tiles.map_flips,
            layout: Layout::from_profile(tiles)?,
            sprite_rules: machine
                .sprite("hardware")
                .map(|profile| assets::SpriteRules {
                    profile,
                    flips: tiles.sprite_flips,
                    per_scanline: tiles.sprites_per_scanline,
                    per_screen: tiles.sprites_per_screen,
                }),
        })
    }

    /// Background tiles that fit beside the project's sprites. Shared tiles
    /// must leave the sprites whole within one group a sprite can number.
    fn background_capacity(&self, sprites: u16) -> u16 {
        if !self.shared_tiles {
            self.capacity
        } else if self.sprite_tiles + sprites <= self.capacity {
            self.capacity - sprites
        } else {
            self.sprite_tiles - sprites
        }
    }

    /// The most sprite tiles that fit beside a background.
    fn sprite_capacity(&self, backgrounds: u16) -> u16 {
        if !self.shared_tiles {
            return self.sprite_tiles;
        }
        let first = self.sprite_tiles.saturating_sub(backgrounds);
        let second = self.capacity - backgrounds.max(self.sprite_tiles);
        first.max(second)
    }

    /// Where the sprites start: straight after the background if they fit in
    /// the first group, or else at the start of the second.
    fn sprite_base(&self, backgrounds: u16, sprites: u16, tiles_per_cell: u16) -> u16 {
        let next = backgrounds.next_multiple_of(tiles_per_cell);
        if self.shared_tiles && next + sprites <= self.sprite_tiles {
            next
        } else {
            self.sprite_tiles
        }
    }
}

/// Whether the command and library can convert tiles for a machine.
#[must_use]
pub fn supports(machine: &str) -> bool {
    Profile::for_machine(machine).is_some()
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
    validate_project(project, profile, assets)?;
    let palettes = Palettes::parse(project.palette_name, project.palettes, profile)?;
    let mut sprites = assets::sprites(assets, profile, palettes.sprites(), sprite_size)?;
    let sprite_count = sprites
        .report
        .as_ref()
        .map_or(0, |report| report.tiles_used as u16);
    let mut bank = Bank::new(
        profile.tile_size,
        profile.background_capacity(sprite_count),
        1,
        profile.flips,
    );
    if bank.capacity == 0 {
        return Err(Refusal::new(
            ErrorKind::Build,
            project.name,
            format!("{sprite_count} sprite tiles leave no room for the blank background tile"),
        ));
    }
    if profile.shared_tiles {
        // Background tiles past the first group go after the sprites.
        bank.gap = Some((profile.sprite_tiles, sprite_count));
    }
    bank.add(vec![
        0;
        (profile.tile_size.0 * profile.tile_size.1) as usize
    ]);
    let mut symbols = Vec::new();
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
            &recolours(input, profile, assets)?,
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
                    symbols.push((glyph_symbol(ch), entry.tile.into()));
                }
                "font"
            }
            InputKind::Screen(name) => {
                let data = profile
                    .layout
                    .map(&map, &regions, &front(name, profile, assets)?)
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
            let symbol = assets::sheet_symbol("BLOCK_", name);
            symbols.extend((0..block.blocks).map(|index| (format!("{symbol}_{index}"), index)));
            let (width, height) = block.size;
            for (label, value) in [
                ("COUNT", block.blocks),
                ("WIDTH", width as usize),
                ("HEIGHT", height as usize),
                ("RECORDS_PER_BLOCK", block.records_per_block),
            ] {
                symbols.push((format!("{symbol}_{label}"), value));
            }
            outputs.push(file);
            input_reports.push(report);
            blocks.push(block);
        }
    }

    let tiles_per_cell = (sprite_size.1 / profile.tile_size.1).max(1) as u16;
    let sprite_base = profile.sprite_base(bank.cells.len() as u16, sprite_count, tiles_per_cell);
    if profile.shared_tiles
        && let Some(report) = &mut sprites.report
    {
        report.pattern_bank = (sprite_base / profile.sprite_tiles) as u8;
        report.tile_capacity = profile.sprite_capacity(bank.cells.len() as u16);
        for cell in report.sheets.iter_mut().flat_map(|sheet| &mut sheet.cells) {
            cell.tile += sprite_base % profile.sprite_tiles;
        }
    }
    let full = usize::from(profile.capacity) * usize::from(profile.banks);
    let chr = profile
        .layout
        .patterns(
            &bank.cells,
            &sprites.cells,
            sprite_base.into(),
            (!profile.shared_tiles).then_some(full),
        )
        .map_err(|error| Refusal::new(ErrorKind::Build, project.name, error))?;
    let pal = profile
        .layout
        .palettes(&palettes.codes)
        .map_err(|error| Refusal::new(ErrorKind::Build, project.palette_name, error))?;
    symbols.push(("BG_TILE_COUNT".into(), bank.cells.len()));
    symbols.push(("SPRITE_TILE_COUNT".into(), sprite_count.into()));
    if profile.shared_tiles {
        symbols.push(("TILE_BYTES".into(), chr.len()));
        if let Some(report) = &sprites.report {
            symbols.push(("SPRITE_TILE_BANK".into(), report.pattern_bank.into()));
            symbols.extend(sprite_symbols(report)?);
        }
    }
    let include = symbols
        .iter()
        .map(|(name, value)| profile.layout.symbol(name, *value))
        .collect::<String>();
    outputs.extend([
        output(project.name, "chr", chr),
        output(project.name, "pal", pal),
        output(project.name, "inc", include.into_bytes()),
    ]);
    Ok(AssetConversion {
        conversion: Conversion {
            outputs,
            report: Report {
                machine: profile.id,
                interpretation: profile.interpretation,
                palettes: palettes.codes,
                background_tiles: bank.cells.len(),
                background_capacity: bank.capacity,
                inputs: input_reports,
            },
        },
        blocks,
        sprites: sprites.report,
    })
}

/// Number every sprite cell, for machines where that is all a program needs.
fn sprite_symbols(report: &SpriteReport) -> Result<Vec<(String, usize)>, Refusal> {
    let mut names = BTreeSet::new();
    let mut symbols = Vec::new();
    for sheet in &report.sheets {
        let stem = Path::new(&sheet.source)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or(&sheet.source);
        let symbol = assets::sheet_symbol("SPRITE_", stem);
        if !names.insert(symbol.clone()) {
            return Err(Refusal::new(
                ErrorKind::Usage,
                &sheet.source,
                format!("another sprite sheet is also named {stem:?}"),
            ));
        }
        symbols.extend(
            sheet
                .cells
                .iter()
                .enumerate()
                .map(|(index, cell)| (format!("{symbol}_{index}"), cell.tile.into())),
        );
    }
    Ok(symbols)
}

/// The map regions to show in another palette, one mask for each palette.
fn recolours(
    input: &Input<'_>,
    profile: &Profile,
    assets: &[Asset<'_>],
) -> Result<Vec<(Vec<bool>, u8)>, Refusal> {
    let InputKind::Screen(name) = input.kind else {
        return Ok(Vec::new());
    };
    assets
        .iter()
        .filter_map(|asset| match asset.kind {
            AssetKind::Recolour { screen, palette } if screen == name => Some((asset, palette)),
            _ => None,
        })
        .map(|(asset, palette)| Ok((assets::mask(asset, profile, profile.region_size)?, palette)))
        .collect()
}

/// The tiles of a screen that stand in front of sprites.
fn front(name: &str, profile: &Profile, assets: &[Asset<'_>]) -> Result<Vec<bool>, Refusal> {
    assets
        .iter()
        .find(|asset| matches!(asset.kind, AssetKind::Front { screen } if screen == name))
        .map_or(Ok(Vec::new()), |asset| {
            assets::mask(asset, profile, profile.tile_size)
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

fn validate_project(
    project: &Project<'_>,
    profile: &Profile,
    assets: &[Asset<'_>],
) -> Result<(), Refusal> {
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
    let mut masks = BTreeSet::new();
    for asset in assets {
        let (screen, slot) = match asset.kind {
            AssetKind::Front { screen } => (screen, None),
            AssetKind::Recolour { screen, palette } => (screen, Some(palette)),
            _ => continue,
        };
        let reason = if !names.contains(&screen.to_lowercase()) {
            format!("mask needs a screen named {screen:?}")
        } else if slot.is_none() && !profile.layout.has_front() {
            format!("{} tiles cannot stand in front of sprites", profile.id)
        } else if slot.is_some_and(|slot| slot >= profile.background_palettes) {
            "mask names an unknown background palette".into()
        } else if !masks.insert((screen.to_lowercase(), slot)) {
            format!("more than one mask of the same kind for {screen:?}")
        } else {
            continue;
        };
        return Err(Refusal::new(ErrorKind::Usage, asset.source, reason));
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
    /// A tile number to skip from, and how many to skip.
    gap: Option<(u16, u16)>,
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
            gap: None,
            cells: Vec::new(),
            entries: BTreeMap::new(),
        }
    }

    fn tiles_used(&self) -> usize {
        self.cells.len() * usize::from(self.tiles_per_cell)
    }

    /// The number the hardware uses for the cell at `index`.
    fn number(&self, index: usize) -> u16 {
        let tile = index as u16 * self.tiles_per_cell;
        match self.gap {
            Some((first, size)) if tile >= first => tile + size,
            _ => tile,
        }
    }

    fn find_or_add(&mut self, pixels: Vec<u8>, fixed_orientation: bool) -> Option<Entry> {
        let found = if self.flips && fixed_orientation {
            // Glyph symbols carry bare tile numbers.
            self.cells
                .iter()
                .position(|tile| *tile == pixels)
                .map(|tile| Entry {
                    tile: self.number(tile),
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
        let tile = self.number(self.cells.len());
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
    recolours: &[(Vec<bool>, u8)],
) -> Result<(Vec<Entry>, Vec<RegionPalette>), Refusal> {
    let (width, height) = image.dimensions();
    let (tw, th) = bank.cell_size;
    let mut regions = Vec::new();
    let mut drawn = Vec::new();
    for y in (0..height).step_by(rh as usize) {
        for x in (0..width).step_by(rw as usize) {
            let region = Region {
                x,
                y,
                width: rw.min(width - x),
                height: rh.min(height - y),
            };
            let shown = recolours
                .iter()
                .find(|(marks, _)| marks[regions.len()])
                .map(|&(_, palette)| palette);
            let palette = palettes.choose(source, image, region, shown)?;
            drawn.push(palette);
            regions.push(RegionPalette {
                region,
                palette: shown.unwrap_or(palette),
            });
        }
    }
    let mut map = Vec::new();
    for y in (0..height).step_by(th as usize) {
        for x in (0..width).step_by(tw as usize) {
            let index = (y / rh) * width.div_ceil(rw) + x / rw;
            let palette = drawn[index as usize];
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
mod tests;
