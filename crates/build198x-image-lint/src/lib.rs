//! Reports where an image breaks what a machine's display can show.
//!
//! The image arrives as RGBA pixels, each of which must be exactly a colour
//! of the machine's palette. Whether a pixel may be see-through depends on
//! the machine: the ZX Spectrum has no see-through pixels, so every pixel
//! counts toward its cell's colours and a sprite's mask does the job instead.
//! The lint never changes the image: it returns findings, grouped by cell, in
//! a fixed order (rule, then cell row, then cell column).
//!
//! The rules come from [`mediaspec198x`]. The converter's "already
//! constrained" pre-pass applies the same cell rule through
//! [`spectrum_cell_fits`], so the converter, `build198x image lint` and the
//! browser build can't disagree.
//!
//! Spectrum first. A machine whose mode has another constraint rule returns
//! [`Error::Unsupported`] until its rule is added here.
//!
//! [`encode_sprite`] turns lint-clean art into the bytes a program draws,
//! following the machine's sprite profile. It runs the lint first and
//! refuses art with findings.
//!
//! [`descale`] reduces art that arrives enlarged, such as a 400% export
//! from an editor, to one pixel per art pixel before either sees it.

use mediaspec198x::{ConstraintRule, Rgb};

mod descale;
mod sprite;

pub use descale::{DescaleError, DescaleOptions, Descaled, Grid, Mixed, descale};
pub use sprite::{EncodeError, Frame, Sprite, SpriteOptions, encode_sprite, sprite_profile};

/// An image as RGBA bytes, four per pixel, row by row.
#[derive(Clone, Copy, Debug)]
pub struct Pixels<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
}

/// What to lint against, beyond the machine.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options<'a> {
    /// Screen mode name; the machine's first mode when `None`.
    pub mode: Option<&'a str>,
    /// Palette interpretation name; the machine's default when `None`.
    pub palette: Option<&'a str>,
    /// The width and height the image must have.
    pub size: Option<(u32, u32)>,
    /// The palette index of the sprite's paper: pixels of any other colour
    /// are its shape, which the mask must cover. Black (0) when `None`.
    pub paper: Option<u8>,
    /// A mask the same size as the image, in black and white only: black
    /// where the sprite clears the background (mask bit 0), white where the
    /// background shows through (mask bit 1).
    pub mask: Option<Pixels<'a>>,
}

/// A cell of the mode's grid, counted from the top left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cell {
    pub row: u32,
    pub column: u32,
}

/// One way the image breaks the machine's limits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finding {
    /// The image isn't whole cells, or isn't the expected size.
    Size {
        width: u32,
        height: u32,
        expected: Option<(u32, u32)>,
        cell_width: u32,
        cell_height: u32,
    },
    /// The mask isn't the image's size, so it wasn't compared.
    MaskSize {
        width: u32,
        height: u32,
        mask_width: u32,
        mask_height: u32,
    },
    /// Pixels that aren't fully opaque, on a machine with no see-through
    /// pixels.
    SeeThrough { cell: Cell, pixels: u32 },
    /// Pixels of a colour the machine can't show.
    OffPalette {
        cell: Cell,
        colour: Rgb,
        pixels: u32,
        /// Index of the nearest palette colour (lowest index on a tie).
        nearest: u8,
    },
    /// A cell's colours break the mode's rule. `colours` are the palette
    /// indices found, ascending; off-palette pixels aren't counted here.
    CellColours { cell: Cell, colours: Vec<u8> },
    /// Mask pixels that are neither black nor white.
    MaskColours { cell: Cell, pixels: u32 },
    /// Shape pixels where the mask is white, so the background would show
    /// through the sprite.
    MaskGap { cell: Cell, pixels: u32 },
}

impl Finding {
    /// The rule's stable name, as `build198x image lint` prints it.
    #[must_use]
    pub const fn rule(&self) -> &'static str {
        match self {
            Finding::Size { .. } => "size",
            Finding::MaskSize { .. } => "mask-size",
            Finding::SeeThrough { .. } => "see-through",
            Finding::OffPalette { .. } => "off-palette",
            Finding::CellColours { .. } => "cell-colours",
            Finding::MaskColours { .. } => "mask-colours",
            Finding::MaskGap { .. } => "mask-gap",
        }
    }

    /// The cell the finding is about, if it's about one.
    #[must_use]
    pub const fn cell(&self) -> Option<Cell> {
        match self {
            Finding::Size { .. } | Finding::MaskSize { .. } => None,
            Finding::SeeThrough { cell, .. }
            | Finding::OffPalette { cell, .. }
            | Finding::CellColours { cell, .. }
            | Finding::MaskColours { cell, .. }
            | Finding::MaskGap { cell, .. } => Some(*cell),
        }
    }

    /// The finding as JSON object members, without the braces: `rule`, `cell`
    /// (`{"column":c,"row":r}` or `null`), then the rule's own data. The CLI's
    /// `--format json` and @build198x/web both use this, so they agree.
    #[must_use]
    pub fn json_fields(&self) -> String {
        let cell = self.cell().map_or_else(
            || "null".to_owned(),
            |c| format!("{{\"column\":{},\"row\":{}}}", c.column, c.row),
        );
        let detail = match self {
            Finding::Size {
                width,
                height,
                expected,
                cell_width,
                cell_height,
            } => format!(
                "\"width\":{width},\"height\":{height},\"expected\":{},\"cell_width\":{cell_width},\"cell_height\":{cell_height}",
                expected.map_or_else(|| "null".to_owned(), |(w, h)| format!("[{w},{h}]"))
            ),
            Finding::MaskSize {
                width,
                height,
                mask_width,
                mask_height,
            } => format!(
                "\"width\":{width},\"height\":{height},\"mask_width\":{mask_width},\"mask_height\":{mask_height}"
            ),
            Finding::OffPalette {
                colour,
                pixels,
                nearest,
                ..
            } => format!(
                "\"colour\":\"#{:02x}{:02x}{:02x}\",\"pixels\":{pixels},\"nearest\":{nearest}",
                colour.r, colour.g, colour.b
            ),
            Finding::CellColours { colours, .. } => format!(
                "\"colours\":[{}]",
                colours
                    .iter()
                    .map(u8::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            Finding::SeeThrough { pixels, .. }
            | Finding::MaskColours { pixels, .. }
            | Finding::MaskGap { pixels, .. } => format!("\"pixels\":{pixels}"),
        };
        format!("\"rule\":\"{}\",\"cell\":{cell},{detail}", self.rule())
    }

    const fn order(&self) -> u8 {
        match self {
            Finding::Size { .. } => 0,
            Finding::MaskSize { .. } => 1,
            Finding::SeeThrough { .. } => 2,
            Finding::OffPalette { .. } => 3,
            Finding::CellColours { .. } => 4,
            Finding::MaskColours { .. } => 5,
            Finding::MaskGap { .. } => 6,
        }
    }
}

/// Why the lint couldn't run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    UnknownMachine(String),
    UnknownMode(String),
    UnknownPalette(String),
    /// The paper index isn't in the palette.
    UnknownPaper(u8),
    /// The machine's mode has no rule this lint knows yet.
    Unsupported(String),
    /// A pixel buffer isn't width × height × 4 bytes.
    BufferLength {
        expected: usize,
        found: usize,
    },
    /// The image has no pixels.
    Empty,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::UnknownMachine(id) => write!(f, "unknown machine `{id}`"),
            Error::UnknownMode(name) => write!(f, "unknown mode `{name}`"),
            Error::UnknownPalette(name) => write!(f, "unknown palette `{name}`"),
            Error::UnknownPaper(index) => write!(f, "paper {index} isn't in the palette"),
            Error::Unsupported(what) => write!(f, "image lint doesn't support {what} yet"),
            Error::BufferLength { expected, found } => {
                write!(f, "expected {expected} bytes of RGBA, found {found}")
            }
            Error::Empty => write!(f, "the image has no pixels"),
        }
    }
}

impl std::error::Error for Error {}

/// The ZX Spectrum attribute rule for one cell's distinct palette indices:
/// at most two colours (one INK, one PAPER), both from the same BRIGHT half.
/// Black is index 0 in both halves, because exact matching takes the lowest
/// index for a colour the palette lists twice. Source: Chris Smith, *The ZX
/// Spectrum ULA* (ZX Design and Media, 2010), chapter 12 (attribute byte).
#[must_use]
pub fn spectrum_cell_fits(distinct: &[u8]) -> bool {
    let normal = distinct.iter().all(|&c| c <= 7);
    let bright = distinct.iter().all(|&c| c == 0 || (9..=15).contains(&c));
    distinct.len() <= 2 && (normal || bright)
}

/// What a mode's rule allows beyond its cells, as an editor needs to know
/// it: whether pixels may be see-through, and which palette colours a mask
/// draws with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaskRules {
    /// Whether a pixel may be see-through. The Spectrum's may not.
    pub see_through: bool,
    /// Palette indices a mask may use where the sprite covers the
    /// background.
    pub covers: &'static [u8],
    /// Palette indices a mask may use where the background shows through.
    pub shows: &'static [u8],
}

/// The mask rules for a mode's constraint rule, or `None` for a rule this
/// lint doesn't support yet.
#[must_use]
pub fn mask_rules(constraint: ConstraintRule) -> Option<MaskRules> {
    rule(constraint).map(|r| MaskRules {
        see_through: r.see_through,
        covers: r.mask_covers,
        shows: r.mask_shows,
    })
}

/// The rule this lint applies for a mode's constraint rule.
fn rule(constraint: ConstraintRule) -> Option<Rule> {
    match constraint {
        ConstraintRule::SpectrumAttr => Some(SPECTRUM),
        _ => None,
    }
}

/// What a mode's rule says about a cell.
struct Rule {
    fits: fn(&[u8]) -> bool,
    /// Whether a pixel may be see-through. The Spectrum's may not.
    see_through: bool,
    /// Palette indices a mask may use for "covers" and "shows".
    mask_covers: &'static [u8],
    mask_shows: &'static [u8],
}

const SPECTRUM: Rule = Rule {
    fits: spectrum_cell_fits,
    see_through: false,
    // Black, and white or bright white.
    mask_covers: &[0],
    mask_shows: &[7, 15],
};

/// How one mask pixel reads.
enum MaskPixel {
    Covers,
    Shows,
    Neither,
}

/// Lints `image` against `machine`'s limits.
///
/// # Errors
///
/// An unknown machine, mode, palette or paper; a machine this lint doesn't
/// support yet; a buffer of the wrong length; or an empty image.
pub fn lint(
    machine: &str,
    image: Pixels<'_>,
    options: &Options<'_>,
) -> Result<Vec<Finding>, Error> {
    let spec =
        mediaspec198x::machine(machine).ok_or_else(|| Error::UnknownMachine(machine.to_owned()))?;
    let mode = match options.mode {
        Some(name) => spec
            .mode(name)
            .ok_or_else(|| Error::UnknownMode(name.to_owned()))?,
        None => spec
            .modes
            .first()
            .ok_or_else(|| Error::Unsupported(spec.name.to_owned()))?,
    };
    let palette = match options.palette {
        Some(name) => spec
            .interpretation(name)
            .ok_or_else(|| Error::UnknownPalette(name.to_owned()))?,
        None => spec
            .default_palette()
            .ok_or_else(|| Error::Unsupported(spec.name.to_owned()))?,
    }
    .colours;
    let unsupported = || Error::Unsupported(format!("{} in {} mode", spec.name, mode.name));
    let rule = rule(mode.constraint).ok_or_else(unsupported)?;
    let grid = mode.cell.ok_or_else(unsupported)?;
    let (cell_width, cell_height) = (u32::from(grid.width), u32::from(grid.height));
    let paper_index = options.paper.unwrap_or(0);
    let paper = *palette
        .get(usize::from(paper_index))
        .ok_or(Error::UnknownPaper(paper_index))?;
    let paper = index_of(palette, paper);
    check_length(image)?;
    if let Some(mask) = options.mask {
        check_length(mask)?;
    }

    let mut findings = Vec::new();
    let Pixels { width, height, .. } = image;
    if width % cell_width != 0
        || height % cell_height != 0
        || options.size.is_some_and(|s| s != (width, height))
    {
        findings.push(Finding::Size {
            width,
            height,
            expected: options.size,
            cell_width,
            cell_height,
        });
    }
    let mask = match options.mask {
        Some(mask) if (mask.width, mask.height) != (width, height) => {
            findings.push(Finding::MaskSize {
                width,
                height,
                mask_width: mask.width,
                mask_height: mask.height,
            });
            None
        }
        other => other,
    };
    let read_mask = |mask: Pixels<'_>, x, y| {
        let (colour, alpha) = pixel(mask, x, y);
        match index_of(palette, colour) {
            Some(i) if alpha == 255 && rule.mask_covers.contains(&i) => MaskPixel::Covers,
            Some(i) if alpha == 255 && rule.mask_shows.contains(&i) => MaskPixel::Shows,
            _ => MaskPixel::Neither,
        }
    };

    let columns = width.div_ceil(cell_width);
    let rows = height.div_ceil(cell_height);
    for row in 0..rows {
        for column in 0..columns {
            let cell = Cell { row, column };
            let mut distinct: Vec<u8> = Vec::new();
            let mut off: Vec<(Rgb, u32)> = Vec::new();
            let (mut see_through, mut mask_colours, mut gaps) = (0u32, 0u32, 0u32);
            for y in row * cell_height..((row + 1) * cell_height).min(height) {
                for x in column * cell_width..((column + 1) * cell_width).min(width) {
                    let covering = mask.map(|mask| read_mask(mask, x, y));
                    if matches!(covering, Some(MaskPixel::Neither)) {
                        mask_colours += 1;
                    }
                    let (colour, alpha) = pixel(image, x, y);
                    if alpha != 255 && !rule.see_through {
                        see_through += 1;
                        continue;
                    }
                    if alpha == 0 {
                        continue;
                    }
                    let index = index_of(palette, colour);
                    match index {
                        Some(index) if !distinct.contains(&index) => distinct.push(index),
                        Some(_) => {}
                        None => match off.iter_mut().find(|(c, _)| *c == colour) {
                            Some((_, count)) => *count += 1,
                            None => off.push((colour, 1)),
                        },
                    }
                    if matches!(covering, Some(MaskPixel::Shows)) && index != paper {
                        gaps += 1;
                    }
                }
            }
            if see_through > 0 {
                findings.push(Finding::SeeThrough {
                    cell,
                    pixels: see_through,
                });
            }
            off.sort_by_key(|(c, _)| (c.r, c.g, c.b));
            for (colour, pixels) in off {
                findings.push(Finding::OffPalette {
                    cell,
                    colour,
                    pixels,
                    nearest: nearest(palette, colour),
                });
            }
            distinct.sort_unstable();
            if !(rule.fits)(&distinct) {
                findings.push(Finding::CellColours {
                    cell,
                    colours: distinct,
                });
            }
            if mask_colours > 0 {
                findings.push(Finding::MaskColours {
                    cell,
                    pixels: mask_colours,
                });
            }
            if gaps > 0 {
                findings.push(Finding::MaskGap { cell, pixels: gaps });
            }
        }
    }
    // Stable: findings within a rule keep their cell order, row by row.
    findings.sort_by_key(Finding::order);
    Ok(findings)
}

fn check_length(image: Pixels<'_>) -> Result<(), Error> {
    if image.width == 0 || image.height == 0 {
        return Err(Error::Empty);
    }
    let expected = image.width as usize * image.height as usize * 4;
    if image.rgba.len() == expected {
        Ok(())
    } else {
        Err(Error::BufferLength {
            expected,
            found: image.rgba.len(),
        })
    }
}

/// The colour at (x, y) and its alpha.
fn pixel(image: Pixels<'_>, x: u32, y: u32) -> (Rgb, u8) {
    let at = (y as usize * image.width as usize + x as usize) * 4;
    let p = &image.rgba[at..at + 4];
    (mediaspec198x::rgb(p[0], p[1], p[2]), p[3])
}

/// The lowest palette index of exactly `colour`, if the palette has it.
fn index_of(palette: &[Rgb], colour: Rgb) -> Option<u8> {
    palette
        .iter()
        .position(|&c| c == colour)
        .and_then(|i| u8::try_from(i).ok())
}

/// The palette index nearest `colour` by squared RGB distance, lowest index
/// on a tie.
fn nearest(palette: &[Rgb], colour: Rgb) -> u8 {
    let distance = |c: &Rgb| {
        let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).pow(2);
        d(c.r, colour.r) + d(c.g, colour.g) + d(c.b, colour.b)
    };
    let mut best = 0;
    for (index, c) in palette.iter().enumerate() {
        if distance(c) < distance(&palette[best]) {
            best = index;
        }
    }
    u8::try_from(best).unwrap_or(u8::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZX: &str = "sinclair-zx-spectrum";
    const BLACK: usize = 0;
    const WHITE: usize = 7;

    fn palette() -> &'static [Rgb] {
        mediaspec198x::machine(ZX)
            .unwrap()
            .default_palette()
            .unwrap()
            .colours
    }

    /// An image of the given size, every pixel one palette colour.
    struct Image {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    }

    impl Image {
        fn filled(width: u32, height: u32, index: usize) -> Self {
            let c = palette()[index];
            Self {
                width,
                height,
                rgba: [c.r, c.g, c.b, 255].repeat((width * height) as usize),
            }
        }
        fn new(width: u32, height: u32) -> Self {
            Self::filled(width, height, BLACK)
        }
        fn rgba(&mut self, x: u32, y: u32, rgba: [u8; 4]) -> &mut Self {
            let at = ((y * self.width + x) * 4) as usize;
            self.rgba[at..at + 4].copy_from_slice(&rgba);
            self
        }
        fn set(&mut self, x: u32, y: u32, colour: Rgb) -> &mut Self {
            self.rgba(x, y, [colour.r, colour.g, colour.b, 255])
        }
        fn index(&mut self, x: u32, y: u32, index: usize) -> &mut Self {
            self.set(x, y, palette()[index])
        }
        fn pixels(&self) -> Pixels<'_> {
            Pixels {
                width: self.width,
                height: self.height,
                rgba: &self.rgba,
            }
        }
    }

    fn rules(image: &Image, options: &Options<'_>) -> Vec<&'static str> {
        lint(ZX, image.pixels(), options)
            .unwrap()
            .iter()
            .map(Finding::rule)
            .collect()
    }

    #[test]
    fn a_cell_of_one_ink_and_one_paper_passes() {
        let mut image = Image::filled(16, 8, 6);
        image.index(0, 0, 2).index(9, 3, 2);
        assert!(rules(&image, &Options::default()).is_empty());
    }

    #[test]
    fn three_colours_in_a_cell_break_the_attribute_rule() {
        let mut image = Image::new(16, 8);
        image.index(8, 0, 2).index(9, 0, 6);
        let findings = lint(ZX, image.pixels(), &Options::default()).unwrap();
        assert_eq!(
            findings,
            vec![Finding::CellColours {
                cell: Cell { row: 0, column: 1 },
                colours: vec![0, 2, 6]
            }]
        );
    }

    #[test]
    fn bright_and_normal_colours_cannot_share_a_cell() {
        let mut image = Image::filled(8, 8, 2);
        image.index(1, 0, 14);
        assert_eq!(rules(&image, &Options::default()), ["cell-colours"]);
        let mut both_bright = Image::filled(8, 8, 10);
        both_bright.index(1, 0, 14);
        assert!(rules(&both_bright, &Options::default()).is_empty());
    }

    #[test]
    fn black_goes_with_either_half() {
        let mut image = Image::new(8, 8);
        image.index(1, 0, 14).index(2, 0, 8);
        assert!(rules(&image, &Options::default()).is_empty());
    }

    // The Spectrum has no see-through pixels: whatever shows around a sprite
    // takes the cell's ink or paper.
    #[test]
    fn see_through_pixels_are_findings_on_the_spectrum() {
        let mut image = Image::filled(8, 8, 2);
        image.rgba(0, 0, [0, 0, 0, 0]).rgba(1, 0, [194, 0, 0, 128]);
        let findings = lint(ZX, image.pixels(), &Options::default()).unwrap();
        assert_eq!(
            findings,
            vec![Finding::SeeThrough {
                cell: Cell { row: 0, column: 0 },
                pixels: 2
            }]
        );
    }

    #[test]
    fn an_off_palette_colour_names_its_nearest() {
        let red = palette()[2];
        let near = mediaspec198x::rgb(red.r - 3, red.g + 2, red.b);
        let mut image = Image::filled(8, 8, 2);
        image.set(0, 0, near).set(1, 0, near);
        let findings = lint(ZX, image.pixels(), &Options::default()).unwrap();
        assert_eq!(findings.len(), 1);
        assert!(
            matches!(
                findings[0],
                Finding::OffPalette {
                    pixels: 2,
                    nearest: 2,
                    ..
                }
            ),
            "{findings:?}"
        );
    }

    #[test]
    fn size_must_be_whole_cells_and_as_expected() {
        assert_eq!(rules(&Image::new(12, 8), &Options::default()), ["size"]);
        let expected = Options {
            size: Some((16, 16)),
            ..Options::default()
        };
        assert_eq!(rules(&Image::new(16, 8), &expected), ["size"]);
        assert!(rules(&Image::new(16, 16), &expected).is_empty());
    }

    /// A sprite of red on black paper, and a mask black where it's red.
    fn sprite_and_mask() -> (Image, Image) {
        let mut sprite = Image::new(8, 8);
        sprite.index(1, 1, 2).index(2, 1, 2);
        let mut mask = Image::filled(8, 8, WHITE);
        mask.index(1, 1, BLACK).index(2, 1, BLACK);
        (sprite, mask)
    }

    #[test]
    fn a_mask_covering_the_shape_passes_and_may_go_beyond_it() {
        let (sprite, mut mask) = sprite_and_mask();
        let options = Options {
            mask: Some(mask.pixels()),
            ..Options::default()
        };
        assert!(rules(&sprite, &options).is_empty());
        // An outline: mask beyond the shape is a real technique, not a fault.
        mask.index(0, 1, BLACK).index(3, 1, BLACK).index(1, 0, 15);
        let options = Options {
            mask: Some(mask.pixels()),
            ..Options::default()
        };
        assert!(rules(&sprite, &options).is_empty());
    }

    #[test]
    fn a_white_mask_pixel_under_the_shape_is_a_gap() {
        let (sprite, mut mask) = sprite_and_mask();
        mask.index(2, 1, WHITE);
        let options = Options {
            mask: Some(mask.pixels()),
            ..Options::default()
        };
        let findings = lint(ZX, sprite.pixels(), &options).unwrap();
        assert_eq!(
            findings,
            vec![Finding::MaskGap {
                cell: Cell { row: 0, column: 0 },
                pixels: 1
            }]
        );
    }

    #[test]
    fn the_paper_decides_the_shape() {
        // On blue paper, the black pixels are the shape and need the mask.
        let mut sprite = Image::filled(8, 8, 1);
        sprite.index(4, 4, BLACK);
        let mask = Image::filled(8, 8, WHITE);
        let blue = Options {
            paper: Some(1),
            mask: Some(mask.pixels()),
            ..Options::default()
        };
        assert_eq!(rules(&sprite, &blue), ["mask-gap"]);
        // On black paper, the blue pixels are, and they all need it.
        let black = Options {
            mask: Some(mask.pixels()),
            ..Options::default()
        };
        let findings = lint(ZX, sprite.pixels(), &black).unwrap();
        assert_eq!(
            findings,
            vec![Finding::MaskGap {
                cell: Cell { row: 0, column: 0 },
                pixels: 63
            }]
        );
    }

    #[test]
    fn a_mask_is_black_and_white_only() {
        let (sprite, mut mask) = sprite_and_mask();
        mask.index(5, 5, 3).rgba(6, 6, [0, 0, 0, 0]);
        let options = Options {
            mask: Some(mask.pixels()),
            ..Options::default()
        };
        let findings = lint(ZX, sprite.pixels(), &options).unwrap();
        assert_eq!(
            findings,
            vec![Finding::MaskColours {
                cell: Cell { row: 0, column: 0 },
                pixels: 2
            }]
        );
    }

    #[test]
    fn a_mask_of_another_size_is_reported_not_compared() {
        let sprite = Image::new(8, 8);
        let mask = Image::filled(16, 8, WHITE);
        let options = Options {
            mask: Some(mask.pixels()),
            ..Options::default()
        };
        assert_eq!(rules(&sprite, &options), ["mask-size"]);
    }

    #[test]
    fn findings_come_in_rule_then_cell_order() {
        let mut image = Image::new(16, 16);
        for (x, y) in [(8, 8), (0, 8), (8, 0)] {
            image.index(x, y, 1).index(x + 1, y, 2);
        }
        image.set(0, 0, mediaspec198x::rgb(1, 2, 3));
        let findings = lint(ZX, image.pixels(), &Options::default()).unwrap();
        let order: Vec<_> = findings.iter().map(|f| (f.rule(), f.cell())).collect();
        let cell = |row, column| Some(Cell { row, column });
        assert_eq!(
            order,
            [
                ("off-palette", cell(0, 0)),
                ("cell-colours", cell(0, 1)),
                ("cell-colours", cell(1, 0)),
                ("cell-colours", cell(1, 1))
            ]
        );
    }

    #[test]
    fn bad_input_is_an_error_not_a_finding() {
        let image = Image::new(8, 8);
        assert_eq!(
            lint("acorn-atom", image.pixels(), &Options::default()),
            Err(Error::UnknownMachine("acorn-atom".into()))
        );
        let short = Pixels {
            width: 8,
            height: 8,
            rgba: &image.rgba[..10],
        };
        assert_eq!(
            lint(ZX, short, &Options::default()),
            Err(Error::BufferLength {
                expected: 256,
                found: 10
            })
        );
        let empty = Pixels {
            width: 0,
            height: 8,
            rgba: &[],
        };
        assert_eq!(lint(ZX, empty, &Options::default()), Err(Error::Empty));
        assert!(matches!(
            lint("commodore-c64", image.pixels(), &Options::default()),
            Err(Error::Unsupported(_))
        ));
        let palette = Options {
            palette: Some("nope"),
            ..Options::default()
        };
        assert_eq!(
            lint(ZX, image.pixels(), &palette),
            Err(Error::UnknownPalette("nope".into()))
        );
        let paper = Options {
            paper: Some(16),
            ..Options::default()
        };
        assert_eq!(
            lint(ZX, image.pixels(), &paper),
            Err(Error::UnknownPaper(16))
        );
    }
}
