//! Declarative graphics-capability specifications for the 198x family machines.
//!
//! This crate is the **authored media capability spec** — the executable
//! single source of truth for what each machine's display hardware can show:
//! screen modes (paper geometry, pixel aspect, cell grids, bitplane counts),
//! the per-cell constraint rules a converter must satisfy, and the palette
//! model (fixed named interpretations, or a parametric gamut). Build198x's
//! converter consumes it to constrain images; Emu198x validates its renderers
//! against it. The spec is *authored* from the family's primary reference
//! library, not extracted from any emulator — with one labelled exception:
//! `emu198x-*` palette interpretations transcribe Emu198x's actual tables by
//! design, citing the emulator source file as provenance. See the binding
//! 198x family decision *`mediaspec198x`: the shared media capability-spec
//! layer* (private).
//!
//! Source citations in this crate name the published book, data sheet or
//! library each fact comes from.
//!
//! Palette interpretation names are **content-versioned and frozen**: a
//! published name (`emu198x-v1`, `pepto-v1`) never changes its values. A
//! corrected table gets a new name (`emu198x-v2`), never an edit — goldens
//! depend on the freeze.
//!
//! Everything is `&'static` data so a whole machine description is a
//! compile-time constant: zero dependencies, no allocation, diffable in
//! review (the same stance as the `isa` crate in Asm198x).

/// This crate's version, surfaced so tools that consume the spec (the
/// `build198x` CLI report's `mediaspec_version` field) can state which spec
/// they converted against.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The complete graphics description of one machine.
///
/// `#[non_exhaustive]`: external consumers (Emu198x pins this crate by git
/// rev) must construct via the spec's own data, never literally — later
/// machines (the Atari ST fast-follow) may add fields.
#[non_exhaustive]
pub struct MachineGraphics {
    /// Stable machine id, kebab-case `manufacturer-system` (Emu198x's naming
    /// discipline), e.g. `"commodore-c64"`.
    pub id: &'static str,
    /// Human display name, e.g. `"Commodore 64"`.
    pub name: &'static str,
    /// Every screen mode this spec models for the machine. Wave-1 scope is
    /// the converter-relevant bitmap modes, not the full hardware mode set.
    pub modes: &'static [ScreenMode],
    /// How colour works on this machine: fixed hardware palette with named
    /// RGB interpretations, or a parametric gamut.
    pub palette: PaletteModel,
    /// The pinned default interpretation name for [`PaletteModel::Fixed`]
    /// machines — `emu198x-v1` where present, so converter output and the
    /// Emu198x smoke harness agree exactly. `None` for gamut machines.
    pub default_interpretation: Option<&'static str>,
    /// Free-form scope notes: hardware features that exist but are
    /// deliberately not modelled (FLASH, EHB, HAM, …), with their sources.
    pub notes: &'static str,
    /// The kinds of sprite this spec models for the machine: software
    /// sprites drawn into a screen mode, or hardware sprites. Empty until a
    /// machine's sprites are authored.
    pub sprites: &'static [SpriteProfile],
}

impl MachineGraphics {
    /// Find a screen mode by name.
    #[must_use]
    pub fn mode(&self, name: &str) -> Option<&ScreenMode> {
        self.modes.iter().find(|m| m.name == name)
    }

    /// Find a named palette interpretation. Always `None` for
    /// [`PaletteModel::Gamut`] machines (their palettes are generated
    /// per image, not named).
    #[must_use]
    pub fn interpretation(&self, name: &str) -> Option<&NamedPalette> {
        match self.palette {
            PaletteModel::Fixed(palettes) => palettes.iter().find(|p| p.name == name),
            PaletteModel::Gamut { .. } => None,
        }
    }

    /// The pinned default palette interpretation, resolved.
    #[must_use]
    pub fn default_palette(&self) -> Option<&NamedPalette> {
        self.interpretation(self.default_interpretation?)
    }

    /// Find a sprite profile by name.
    #[must_use]
    pub fn sprite(&self, name: &str) -> Option<&SpriteProfile> {
        self.sprites.iter().find(|s| s.name == name)
    }
}

/// One screen mode: the geometry and constraint shape a converter targets.
///
/// `#[non_exhaustive]`: later machines may add fields; consume via the
/// spec's data, never by literal construction outside this crate.
#[non_exhaustive]
pub struct ScreenMode {
    /// Mode name, unique within the machine, e.g. `"multicolour-bitmap"`.
    pub name: &'static str,
    /// Paper (active bitmap area) width in mode pixels.
    pub paper_width: u16,
    /// Paper height in mode pixels.
    pub paper_height: u16,
    /// Pixel aspect ratio as a small integer ratio, width : height of one
    /// mode pixel **relative to the machine's single-width pixel taken as
    /// 1:1**. This is a mode-relative shape, not a calibrated TV aspect:
    /// C64 multicolour pixels are double-wide (2:1), Amiga hires pixels are
    /// half-width (1:2). Each mode documents its value's source.
    pub pixel_aspect: Ratio,
    /// The attribute cell grid, where the mode has one. `None` for planar
    /// modes (colour constraints are per-screen, not per-cell).
    pub cell: Option<CellGrid>,
    /// The constraint rule the converter must satisfy for this mode.
    pub constraint: ConstraintRule,
    /// Border geometry around the paper, where the primary sources document
    /// it in converter-usable pixel terms. `None` until the Emu198x harness
    /// refines it (the syntheses document border *timing* and display-window
    /// *placement*, not a paper-relative border rectangle).
    pub border: Option<BorderGeometry>,
}

impl ScreenMode {
    /// Bitplane count for planar modes (the maximum the mode supports);
    /// `None` for cell/attribute modes.
    #[must_use]
    pub const fn planes(&self) -> Option<u8> {
        match self.constraint {
            ConstraintRule::Planar { max_planes } => Some(max_planes),
            _ => None,
        }
    }
}

/// A small integer ratio (used for pixel aspect). Components are nonzero.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ratio {
    pub horizontal: u8,
    pub vertical: u8,
}

impl Ratio {
    /// The machine-relative square pixel.
    pub const SQUARE: Ratio = Ratio::new(1, 1);

    /// Build a ratio.
    #[must_use]
    pub const fn new(horizontal: u8, vertical: u8) -> Self {
        Self {
            horizontal,
            vertical,
        }
    }
}

/// The attribute cell grid of a cell-constrained mode.
///
/// `#[non_exhaustive]`: later machines may add fields; consume via the
/// spec's data, never by literal construction outside this crate.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub struct CellGrid {
    /// Cell width in mode pixels.
    pub width: u8,
    /// Cell height in mode pixels.
    pub height: u8,
    /// Colours freely choosable *per cell* (globals such as the C64
    /// multicolour shared background are not counted here — they live in
    /// the [`ConstraintRule`]).
    pub free_colours: u8,
}

/// The colour-constraint rule a converter must interpret for a mode. Each
/// variant names a concrete hardware rule; the geometric numbers live in the
/// mode's [`CellGrid`] so they are stated once.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
///
/// `#[non_exhaustive]`: new machines bring new constraint rules (the Atari
/// ST fast-follow), so external matches must carry a wildcard arm.
#[non_exhaustive]
pub enum ConstraintRule {
    /// A map of tile numbers. The mode's cell grid gives the palette region.
    Tiles(&'static TileProfile),
    /// ZX Spectrum attribute rule: per 8×8 cell, one INK and one PAPER
    /// colour (each 0–7), both drawn from the *same* brightness half as
    /// selected by the cell's BRIGHT bit — BRIGHT applies to ink and paper
    /// together, never separately. Black is shared across the two halves
    /// (the bright bit has no effect when no primaries are active).
    /// Source: Chris Smith, *The ZX Spectrum ULA* (ZX Design and Media,
    /// 2010), chapter 12 (attribute byte format; the BRIGHT bit applies to
    /// the colour multiplexer's output, so to INK and PAPER together).
    SpectrumAttr,
    /// C64 standard ("hires") bitmap rule: per 8×8 cell, two freely chosen
    /// colours from the 16-colour palette (the cell's screen-RAM byte
    /// carries both nybbles). Source:
    /// *Commodore 64 Programmer's Reference Guide* (Commodore, 1983),
    /// chapter 3 (standard bitmap mode).
    C64Hires,
    /// C64 multicolour bitmap rule: per 4×8 cell of double-wide pixels,
    /// three freely chosen per-cell colours (screen-RAM upper and lower
    /// nybbles plus the colour-RAM nybble) plus **one global background
    /// colour** (`$D021`) shared by every cell on screen. Source:
    /// *Commodore 64 Programmer's Reference Guide* (Commodore, 1983),
    /// chapter 3 (multicolour bitmap mode).
    C64Multicolour,
    /// Planar bitplane rule: up to `max_planes` bitplanes give a per-screen
    /// indexed palette of `2^planes` entries; the palette itself is
    /// generated per image and rounded to the machine's gamut depth. No
    /// per-cell constraint.
    Planar {
        /// Maximum bitplane count the mode supports.
        max_planes: u8,
    },
}

/// Border geometry around the paper, in mode pixels.
///
/// `#[non_exhaustive]`: later machines may add fields; consume via the
/// spec's data, never by literal construction outside this crate.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub struct BorderGeometry {
    pub left: u16,
    pub right: u16,
    pub top: u16,
    pub bottom: u16,
}

/// One kind of sprite a machine can show: its sizes, how its pixels become
/// bytes, where its colours come from, and how the background shows
/// through it.
///
/// The axes are shared with the tile-machine model planned for `build198x
/// tiles` (the plan in `docs/plans/2026-12-01-nes-tiles.md`), so a
/// machine's sprites and tiles are described in the same terms.
///
/// `#[non_exhaustive]`: hardware-sprite machines will add fields (sprites
/// per line, shared colours); consume via the spec's data, never by literal
/// construction outside this crate.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub struct SpriteProfile {
    /// Profile name, unique within the machine, e.g. `"software-masked"`.
    pub name: &'static str,
    /// The screen mode whose palette applies, and whose cell rule applies
    /// too when [`SpriteColour::ScreenCells`] is the colour source.
    pub mode: &'static str,
    /// Allowed widths are whole multiples of this, in mode pixels.
    pub width_step: u8,
    /// Allowed heights are whole multiples of this, in mode pixels.
    pub height_step: u8,
    /// The widest sprite, where the hardware sets one; `None` for software
    /// sprites, which any size of screen can hold.
    pub max_width: Option<u16>,
    /// The tallest sprite, where the hardware sets one.
    pub max_height: Option<u16>,
    /// How pixels become bytes.
    pub pixels: PixelEncoding,
    /// Where the sprite's colours come from.
    pub colour: SpriteColour,
    /// How the background shows through the sprite.
    pub show_through: ShowThrough,
    /// The order the sprite's bytes are stored in.
    pub layout: SpriteLayout,
    /// Free-form scope notes: what exists but isn't modelled, with sources.
    pub notes: &'static str,
}

/// Tile storage and palette limits for a mapped screen mode.
/// The parent mode supplies dimensions, pixel aspect and palette regions.
/// The machine supplies the colour interpretation and sprite cell sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TileProfile {
    pub width: u8,
    pub height: u8,
    pub pixels: PixelEncoding,
    pub background_palettes: u8,
    /// Palettes used by sprites alone. Zero when they share the background's.
    pub sprite_palettes: u8,
    /// The background palette sprites use when they have none of their own.
    pub sprite_background_palette: Option<u8>,
    pub colours_per_palette: u8,
    /// Indices common to every declared palette, including sprite slots.
    pub shared_indices: &'static [u8],
    pub background_prefix: &'static str,
    pub sprite_prefix: &'static str,
    pub tiles_per_bank: u16,
    pub banks: u8,
    /// Whether backgrounds and sprites draw from the same tile budget.
    pub shared_tiles: bool,
    /// Tiles a sprite can number. With shared tiles, all sprites use one
    /// aligned group of this many.
    pub sprite_tiles: u16,
    pub map_entry_bytes: u8,
    pub attributes: TileAttributes,
    pub map_flips: bool,
    pub sprite_flips: bool,
    pub sprites_per_scanline: u8,
    pub sprites_per_screen: u8,
}

/// Where the palette choice for a map region is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TileAttributes {
    /// Four two-bit selectors in reading order per byte, one per quadrant.
    Quadrants,
    /// Attribute bits in each tile's own map entry.
    InEntry,
}

/// How a sprite's or tile's pixels become bytes.
///
/// `#[non_exhaustive]`: planar layouts (separate planes per tile, planes
/// interleaved per row) arrive with the machines that use them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum PixelEncoding {
    /// Pixels packed side by side, `bits_per_pixel` each, the leftmost pixel
    /// in the byte's most significant bits.
    Packed {
        /// Bits per pixel: 1, 2, 4 or 8.
        bits_per_pixel: u8,
    },
    /// Each tile stores all rows of plane zero, then all of plane one, etc.
    PlanesPerTile { bits_per_pixel: u8 },
    /// Each row stores its planes together, least significant plane first.
    PlanesPerRow { bits_per_pixel: u8 },
}

/// Where a sprite's colours come from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum SpriteColour {
    /// The sprite is drawn into the screen, so the profile's screen mode's
    /// cell rule applies to it, cell by cell.
    ScreenCells,
    /// Each sprite selects one of the mode's sprite palettes.
    PalettePerSprite,
    /// Every sprite uses the same palette.
    FixedPalette,
}

/// How the background shows through a sprite.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum ShowThrough {
    /// A separate 1-bit mask, the sprite's size, drawn as
    /// `screen' = (screen AND mask) OR data`: a mask bit of 0 covers the
    /// background and 1 lets it show.
    Mask,
    /// Pixels with palette index zero let the background show through.
    TransparentZero,
}

/// The order a sprite's bytes are stored in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum SpriteLayout {
    /// Rows top to bottom, each row's bytes left to right. A mask, where
    /// there is one, is a separate block in the same order; colour
    /// attributes, where there are any, are a third block, one byte per
    /// cell, cells left to right and then top to bottom. A sheet repeats
    /// the blocks for each frame, frames in reading order.
    SeparateBlocks,
    /// Consecutive tiles, top first. Tall pairs start on an even tile.
    VerticalPairs,
}

/// How colour works on a machine.
///
/// `#[non_exhaustive]`: new machines may bring new palette models, so
/// external matches must carry a wildcard arm.
#[non_exhaustive]
pub enum PaletteModel {
    /// A fixed hardware palette whose RGB rendering is a matter of
    /// *interpretation* — each [`NamedPalette`] is one content-versioned,
    /// frozen interpretation of the same hardware colours.
    Fixed(&'static [NamedPalette]),
    /// A parametric gamut: the hardware has programmable colour registers
    /// with `bits_per_gun` bits per RGB channel; per-image palettes are
    /// generated, then rounded to this depth.
    Gamut {
        /// Bits per RGB gun, e.g. 4 on Amiga OCS (4096-colour gamut).
        bits_per_gun: u8,
    },
}

impl PaletteModel {
    /// Total colours the gamut can express (`None` for fixed palettes —
    /// read the interpretation's `colours` length instead).
    #[must_use]
    pub const fn gamut_size(&self) -> Option<u32> {
        match self {
            PaletteModel::Fixed(_) => None,
            PaletteModel::Gamut { bits_per_gun } => Some(1 << (3 * *bits_per_gun as u32)),
        }
    }
}

/// One content-versioned RGB interpretation of a fixed hardware palette.
///
/// **Frozen once published**: the values behind a name never change; a
/// corrected table is a new name (`…-v2`).
///
/// `#[non_exhaustive]`: later spec revisions may add fields; consume via
/// the spec's data, never by literal construction outside this crate.
#[non_exhaustive]
pub struct NamedPalette {
    /// Content-versioned name, e.g. `"emu198x-v1"`, `"pepto-v1"`.
    pub name: &'static str,
    /// Provenance: the file (umbrella-relative path) these values were
    /// transcribed from.
    pub source: &'static str,
    /// RGB triple per hardware colour index, in hardware index order.
    pub colours: &'static [Rgb],
}

/// An 8-bit-per-channel RGB triple.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// Build an [`Rgb`] (const-context ergonomics for palette tables).
#[must_use]
pub const fn rgb(r: u8, g: u8, b: u8) -> Rgb {
    Rgb { r, g, b }
}

pub mod commodore_amiga_ocs;
pub mod commodore_c64;
pub mod nintendo_nes;
pub mod sega_master_system;
pub mod sinclair_zx_spectrum;

/// Every machine this spec describes ([`machines`] is the public road in).
const MACHINES: &[&MachineGraphics] = &[
    &sinclair_zx_spectrum::MACHINE,
    &commodore_c64::MACHINE,
    &commodore_amiga_ocs::MACHINE,
    &nintendo_nes::MACHINE,
    &sega_master_system::MACHINE,
];

/// All machines.
#[must_use]
pub const fn machines() -> &'static [&'static MachineGraphics] {
    MACHINES
}

/// Find a machine by id (e.g. `"commodore-c64"`).
#[must_use]
pub fn machine(id: &str) -> Option<&'static MachineGraphics> {
    MACHINES.iter().copied().find(|m| m.id == id)
}
