//! Turns lint-clean sprite art into the bytes a program draws.
//!
//! The machine's sprite profile in [`mediaspec198x`] says how: its sizes,
//! how pixels become bytes, where colours come from, how the background
//! shows through, and the byte layout. The encoder refuses art the lint
//! finds fault with, so it never encodes what the machine can't show.
//!
//! A sheet holds frames of one size, read left to right and then top to
//! bottom. A single sprite is a sheet of one frame.
//!
//! Spectrum first: 1 bit per pixel, the attribute rule, a mask, and
//! separate blocks. Another profile returns [`Error::Unsupported`] until
//! its axes are implemented here.

use mediaspec198x::{
    ConstraintRule, PixelEncoding, ShowThrough, SpriteColour, SpriteLayout, SpriteProfile,
};

use crate::{Error, Finding, Options, Pixels, index_of, lint, pixel};

/// What to encode, beyond the machine and the art.
#[derive(Clone, Copy, Debug, Default)]
pub struct SpriteOptions<'a> {
    /// Sprite profile name; the machine's first profile when `None`.
    pub profile: Option<&'a str>,
    /// Palette interpretation name; the machine's default when `None`.
    pub palette: Option<&'a str>,
    /// The palette index of the sprite's paper, as the lint takes it. Black
    /// (0) when `None`.
    pub paper: Option<u8>,
    /// The mask, the art's size, in black (covers) and white (shows).
    pub mask: Option<Pixels<'a>>,
    /// The width and height of one frame; the whole image when `None`.
    pub frame: Option<(u32, u32)>,
}

/// The bytes for one frame, in the profile's layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// Rows top to bottom, each row's bytes left to right, the leftmost
    /// pixel in bit 7. A 1 bit is ink.
    pub bitmap: Vec<u8>,
    /// The mask in the same order as the bitmap: 0 covers the background,
    /// 1 lets it show. `None` when no mask was given.
    pub mask: Option<Vec<u8>>,
    /// One attribute byte per 8×8 cell, cells left to right and then top to
    /// bottom, laid out `FBPPPIII` with FLASH always 0.
    pub attributes: Vec<u8>,
}

/// An encoded sprite or sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sprite {
    pub frame_width: u32,
    pub frame_height: u32,
    /// Frames in reading order.
    pub frames: Vec<Frame>,
}

/// Why the art wasn't encoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EncodeError {
    /// The lint couldn't run, or the profile isn't one this encoder knows.
    Lint(Error),
    /// The sprite profile isn't the machine's.
    UnknownProfile(String),
    /// The machine has no sprite profiles.
    NoProfile(String),
    /// The art breaks the machine's limits. Nothing was encoded.
    Findings(Vec<Finding>),
    /// The frame size doesn't divide the image, or isn't a size the
    /// profile allows.
    FrameSize {
        width: u32,
        height: u32,
        frame_width: u32,
        frame_height: u32,
        width_step: u32,
        height_step: u32,
    },
}

impl From<Error> for EncodeError {
    fn from(error: Error) -> Self {
        EncodeError::Lint(error)
    }
}

impl std::fmt::Display for EncodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EncodeError::Lint(error) => error.fmt(f),
            EncodeError::UnknownProfile(name) => write!(f, "unknown sprite profile `{name}`"),
            EncodeError::NoProfile(machine) => write!(f, "{machine} has no sprite profile yet"),
            EncodeError::Findings(findings) => {
                write!(
                    f,
                    "the art breaks the machine's limits ({} findings)",
                    findings.len()
                )
            }
            EncodeError::FrameSize {
                width,
                height,
                frame_width,
                frame_height,
                width_step,
                height_step,
            } => write!(
                f,
                "{frame_width}×{frame_height} frames don't fit a {width}×{height} sheet; \
                 frames must divide it and be multiples of {width_step}×{height_step}"
            ),
        }
    }
}

impl std::error::Error for EncodeError {}

/// The machine's sprite profile by name, or its first when `name` is `None`.
///
/// # Errors
///
/// An unknown machine or profile, or a machine with no sprite profile.
pub fn sprite_profile(
    machine: &str,
    name: Option<&str>,
) -> Result<&'static SpriteProfile, EncodeError> {
    let spec =
        mediaspec198x::machine(machine).ok_or_else(|| Error::UnknownMachine(machine.to_owned()))?;
    match name {
        Some(name) => spec
            .sprite(name)
            .ok_or_else(|| EncodeError::UnknownProfile(name.to_owned())),
        None => spec
            .sprites
            .first()
            .ok_or_else(|| EncodeError::NoProfile(spec.name.to_owned())),
    }
}

/// Encodes `image` as `machine`'s sprite.
///
/// # Errors
///
/// An unknown machine, palette, paper or profile; a profile this encoder
/// doesn't support yet; frames that don't fit the sheet; or art with lint
/// findings, which are returned in full.
pub fn encode_sprite(
    machine: &str,
    image: Pixels<'_>,
    options: &SpriteOptions<'_>,
) -> Result<Sprite, EncodeError> {
    let profile = sprite_profile(machine, options.profile)?;
    let spec =
        mediaspec198x::machine(machine).ok_or_else(|| Error::UnknownMachine(machine.to_owned()))?;
    let mode = spec
        .mode(profile.mode)
        .ok_or_else(|| Error::UnknownMode(profile.mode.to_owned()))?;
    let unsupported = || Error::Unsupported(format!("{} sprite `{}`", spec.name, profile.name));
    if !supported(profile) || mode.constraint != ConstraintRule::SpectrumAttr {
        return Err(unsupported().into());
    }
    let cell = mode.cell.ok_or_else(unsupported)?;
    let (cell_width, cell_height) = (u32::from(cell.width), u32::from(cell.height));

    let findings = lint(
        machine,
        image,
        &Options {
            mode: Some(profile.mode),
            palette: options.palette,
            size: None,
            paper: options.paper,
            mask: options.mask,
        },
    )?;
    if !findings.is_empty() {
        return Err(EncodeError::Findings(findings));
    }

    let (frame_width, frame_height) = options.frame.unwrap_or((image.width, image.height));
    // Frames are whole profile steps and whole cells, which for the
    // Spectrum are the same 8 pixels.
    let width_step = u32::from(profile.width_step);
    let height_step = u32::from(profile.height_step);
    let fits = |frame: u32, sheet: u32, step: u32, cell: u32| {
        frame > 0
            && sheet.is_multiple_of(frame)
            && frame.is_multiple_of(step)
            && frame.is_multiple_of(cell)
    };
    if !fits(frame_width, image.width, width_step, cell_width)
        || !fits(frame_height, image.height, height_step, cell_height)
    {
        return Err(EncodeError::FrameSize {
            width: image.width,
            height: image.height,
            frame_width,
            frame_height,
            width_step: width_step.max(cell_width),
            height_step: height_step.max(cell_height),
        });
    }

    let palette = match options.palette {
        Some(name) => spec.interpretation(name),
        None => spec.default_palette(),
    }
    .ok_or_else(unsupported)?
    .colours;
    let paper = options.paper.unwrap_or(0);
    let colour_at = |art: Pixels<'_>, x, y| index_of(palette, pixel(art, x, y).0).unwrap_or(paper);

    let mut frames = Vec::new();
    for top in (0..image.height).step_by(frame_height as usize) {
        for left in (0..image.width).step_by(frame_width as usize) {
            let mut attributes = Vec::new();
            let mut inks = Vec::new();
            for row in (top..top + frame_height).step_by(cell_height as usize) {
                for column in (left..left + frame_width).step_by(cell_width as usize) {
                    let mut colours = Vec::new();
                    for y in row..row + cell_height {
                        for x in column..column + cell_width {
                            let c = colour_at(image, x, y);
                            if !colours.contains(&c) {
                                colours.push(c);
                            }
                        }
                    }
                    let (ink, byte) = spectrum_attribute(&colours, paper);
                    inks.push(ink);
                    attributes.push(byte);
                }
            }
            let cells_across = frame_width / cell_width;
            let ink_at = |x: u32, y: u32| {
                let cell = (y - top) / cell_height * cells_across + (x - left) / cell_width;
                inks[cell as usize]
            };
            let bitmap = pack_rows(left, top, frame_width, frame_height, |x, y| {
                colour_at(image, x, y) == ink_at(x, y)
            });
            let mask = options.mask.map(|mask| {
                // The lint has checked every mask pixel is black or white.
                pack_rows(left, top, frame_width, frame_height, |x, y| {
                    colour_at(mask, x, y) != 0
                })
            });
            frames.push(Frame {
                bitmap,
                mask,
                attributes,
            });
        }
    }
    Ok(Sprite {
        frame_width,
        frame_height,
        frames,
    })
}

/// Whether this encoder implements every axis of `profile`.
fn supported(profile: &SpriteProfile) -> bool {
    matches!(profile.pixels, PixelEncoding::Packed { bits_per_pixel: 1 })
        && matches!(profile.colour, SpriteColour::ScreenCells)
        && matches!(profile.show_through, ShowThrough::Mask)
        && matches!(profile.layout, SpriteLayout::SeparateBlocks)
}

/// One cell's ink and its attribute byte, from the palette indices in the
/// cell, which the lint has checked fit the attribute rule.
///
/// The sprite's paper stays paper. A cell without it takes its lower colour
/// as paper and its higher as ink. A cell with no ink takes white ink, or
/// black on white paper, so whatever is drawn there stays visible.
/// Source: Chris Smith, *The ZX Spectrum ULA* (ZX Design and Media, 2010),
/// chapter 12 (attribute byte `FBPPPIII`; BRIGHT is the cell's).
fn spectrum_attribute(colours: &[u8], paper: u8) -> (u8, u8) {
    let mut others: Vec<u8> = colours.iter().copied().filter(|&c| c != paper).collect();
    others.sort_unstable();
    let (paper, ink) = match others.as_slice() {
        [] => (paper, if paper % 8 == 7 { 0 } else { 7 }),
        [ink] => (paper, *ink),
        [low, high, ..] => (*low, *high),
    };
    // Only colours drawn in the cell set BRIGHT: a paper or default ink that
    // no pixel shows mustn't brighten the ones that are there.
    let bright = colours.iter().any(|&c| c > 8);
    let byte = (u8::from(bright) << 6) | ((paper % 8) << 3) | (ink % 8);
    (ink, byte)
}

/// Packs a frame's pixels into rows of bytes, the leftmost pixel in bit 7.
fn pack_rows(
    left: u32,
    top: u32,
    width: u32,
    height: u32,
    set: impl Fn(u32, u32) -> bool,
) -> Vec<u8> {
    let mut bytes = Vec::with_capacity((width / 8 * height) as usize);
    for y in top..top + height {
        for byte_left in (left..left + width).step_by(8) {
            let mut byte = 0u8;
            for bit in 0..8 {
                if set(byte_left + bit, y) {
                    byte |= 0x80 >> bit;
                }
            }
            bytes.push(byte);
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use mediaspec198x::Rgb;

    const ZX: &str = "sinclair-zx-spectrum";

    fn palette() -> &'static [Rgb] {
        mediaspec198x::machine(ZX)
            .unwrap()
            .default_palette()
            .unwrap()
            .colours
    }

    /// Art drawn as text, one character per pixel: `.` black, `1`–`7` the
    /// normal colours, `a`–`g` bright blue to bright white (9–15).
    struct Art {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    }

    impl Art {
        fn new(rows: &[&str]) -> Self {
            let mut rgba = Vec::new();
            for row in rows {
                for ch in row.chars() {
                    let index = match ch {
                        '.' => 0,
                        '1'..='7' => ch as usize - '0' as usize,
                        'a'..='g' => ch as usize - 'a' as usize + 9,
                        _ => panic!("no colour for {ch:?}"),
                    };
                    let c = palette()[index];
                    rgba.extend([c.r, c.g, c.b, 255]);
                }
            }
            Self {
                width: rows[0].len() as u32,
                height: rows.len() as u32,
                rgba,
            }
        }

        fn pixels(&self) -> Pixels<'_> {
            Pixels {
                width: self.width,
                height: self.height,
                rgba: &self.rgba,
            }
        }
    }

    /// A small arrow in red on black.
    const ARROW: [&str; 8] = [
        "...2....", "...22...", "...222..", "22222222", "22222222", "...222..", "...22...",
        "...2....",
    ];
    const ARROW_BYTES: [u8; 8] = [
        0b0001_0000,
        0b0001_1000,
        0b0001_1100,
        0b1111_1111,
        0b1111_1111,
        0b0001_1100,
        0b0001_1000,
        0b0001_0000,
    ];

    fn encode(art: &Art, options: &SpriteOptions<'_>) -> Result<Sprite, EncodeError> {
        encode_sprite(ZX, art.pixels(), options)
    }

    #[test]
    fn an_eight_by_eight_shape_is_one_byte_per_row() {
        let sprite = encode(&Art::new(&ARROW), &SpriteOptions::default()).unwrap();
        assert_eq!((sprite.frame_width, sprite.frame_height), (8, 8));
        assert_eq!(sprite.frames.len(), 1);
        let frame = &sprite.frames[0];
        assert_eq!(frame.bitmap, ARROW_BYTES);
        // Red ink (2) on black paper (0), not bright.
        assert_eq!(frame.attributes, [0b00_000_010]);
        assert_eq!(frame.mask, None);
    }

    #[test]
    fn mirroring_the_art_reverses_each_byte() {
        let mirrored: Vec<String> = ARROW.iter().map(|r| r.chars().rev().collect()).collect();
        let mirrored: Vec<&str> = mirrored.iter().map(String::as_str).collect();
        let sprite = encode(&Art::new(&mirrored), &SpriteOptions::default()).unwrap();
        let reversed: Vec<u8> = ARROW_BYTES.iter().map(|b| b.reverse_bits()).collect();
        assert_eq!(sprite.frames[0].bitmap, reversed);
    }

    #[test]
    fn a_two_ink_sprite_has_an_attribute_per_cell() {
        // Top left red, top right bright yellow, bottom left empty, bottom
        // right yellow on a blue cell with no black.
        let art = Art::new(&[
            "2.......f.......",
            "........f.......",
            "................",
            "................",
            "................",
            "................",
            "................",
            "................",
            "........11111111",
            "........11111111",
            "........66666666",
            "........66666666",
            "........11111111",
            "........11111111",
            "........11111111",
            "........11111111",
        ]);
        let sprite = encode(&art, &SpriteOptions::default()).unwrap();
        let frame = &sprite.frames[0];
        assert_eq!(frame.bitmap.len(), 32, "two bytes a row, sixteen rows");
        assert_eq!(&frame.bitmap[0..4], [0x80, 0x80, 0x00, 0x80]);
        // The blue-and-yellow cell has no black, so blue (1) is its paper
        // and yellow (6) its ink: only the yellow rows are set.
        assert_eq!(&frame.bitmap[16..24], [0, 0, 0, 0, 0, 0xFF, 0, 0xFF]);
        assert_eq!(
            frame.attributes,
            [
                0b00_000_010, // red on black
                0b01_000_110, // BRIGHT yellow on black
                0b00_000_111, // no ink: white on black
                0b00_001_110, // yellow on blue
            ]
        );
    }

    #[test]
    fn only_colours_drawn_in_a_cell_set_bright() {
        // On bright blue paper (9), a cell drawn wholly in normal red shows
        // no blue, so it stays normal: red ink, blue paper, BRIGHT off.
        let art = Art::new(&["22222222"; 8]);
        let options = SpriteOptions {
            paper: Some(9),
            ..SpriteOptions::default()
        };
        let sprite = encode(&art, &options).unwrap();
        assert_eq!(sprite.frames[0].attributes, [0b00_001_010]);
        assert_eq!(sprite.frames[0].bitmap, [0xFF; 8]);
    }

    #[test]
    fn the_mask_is_packed_like_the_bitmap() {
        let art = Art::new(&ARROW);
        // A mask one pixel wider than the arrow on every side, where it can.
        let mask = Art::new(&[
            "777...77", "77.....7", "77......", "........", "........", "77......", "77.....7",
            "777...77",
        ]);
        let options = SpriteOptions {
            mask: Some(mask.pixels()),
            ..SpriteOptions::default()
        };
        let sprite = encode(&art, &options).unwrap();
        assert_eq!(
            sprite.frames[0].mask,
            Some(vec![
                0b1110_0011,
                0b1100_0001,
                0b1100_0000,
                0b0000_0000,
                0b0000_0000,
                0b1100_0000,
                0b1100_0001,
                0b1110_0011,
            ])
        );
    }

    #[test]
    fn a_sheet_encodes_its_frames_in_reading_order() {
        let up: Vec<String> = (0..8).map(|y| ARROW[7 - y].to_owned()).collect();
        let rows: Vec<String> = (0..8)
            .map(|y| format!("{}{}", ARROW[y], up[y].replace('2', "4")))
            .collect();
        let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
        let sheet = Art::new(&rows);
        let options = SpriteOptions {
            frame: Some((8, 8)),
            ..SpriteOptions::default()
        };
        let sprite = encode(&sheet, &options).unwrap();
        assert_eq!(sprite.frames.len(), 2);
        // Each frame encodes as that drawing would on its own.
        let alone = encode(&Art::new(&ARROW), &SpriteOptions::default()).unwrap();
        assert_eq!(sprite.frames[0], alone.frames[0]);
        let flipped: Vec<u8> = ARROW_BYTES.iter().rev().copied().collect();
        assert_eq!(sprite.frames[1].bitmap, flipped);
        assert_eq!(sprite.frames[1].attributes, [0b00_000_100]);
    }

    #[test]
    fn a_sheet_reads_across_before_down() {
        // Four frames, each one solid ink: blue, red / magenta, green.
        let mut rows = vec!["1111111122222222"; 8];
        rows.extend(["3333333344444444"; 8]);
        let options = SpriteOptions {
            frame: Some((8, 8)),
            ..SpriteOptions::default()
        };
        let sprite = encode(&Art::new(&rows), &options).unwrap();
        let inks: Vec<u8> = sprite
            .frames
            .iter()
            .map(|f| f.attributes[0] & 0b111)
            .collect();
        assert_eq!(inks, [1, 2, 3, 4]);
    }

    #[test]
    fn frames_must_divide_the_sheet_in_whole_cells() {
        let sheet = Art::new(&["................"; 8]);
        for frame in [(12, 8), (8, 4), (16, 16), (0, 8)] {
            let options = SpriteOptions {
                frame: Some(frame),
                ..SpriteOptions::default()
            };
            assert!(
                matches!(encode(&sheet, &options), Err(EncodeError::FrameSize { .. })),
                "{frame:?}"
            );
        }
    }

    #[test]
    fn art_with_findings_is_refused_with_them() {
        let mut rows = ARROW;
        rows[0] = "...2...6";
        let Err(EncodeError::Findings(findings)) =
            encode(&Art::new(&rows), &SpriteOptions::default())
        else {
            panic!("three colours in a cell should be refused");
        };
        let rules: Vec<_> = findings.iter().map(Finding::rule).collect();
        assert_eq!(rules, ["cell-colours"]);
    }

    #[test]
    fn a_mask_gap_is_refused() {
        let mask = Art::new(&["7..7...."; 8]);
        let options = SpriteOptions {
            mask: Some(mask.pixels()),
            ..SpriteOptions::default()
        };
        let Err(EncodeError::Findings(findings)) = encode(&Art::new(&ARROW), &options) else {
            panic!("a white mask under the shape should be refused");
        };
        assert!(findings.iter().all(|f| f.rule() == "mask-gap"));
    }

    #[test]
    fn unknown_profiles_and_machines_are_errors() {
        let art = Art::new(&ARROW);
        let options = SpriteOptions {
            profile: Some("hardware"),
            ..SpriteOptions::default()
        };
        assert_eq!(
            encode(&art, &options),
            Err(EncodeError::UnknownProfile("hardware".to_owned()))
        );
        assert_eq!(
            encode_sprite("commodore-c64", art.pixels(), &SpriteOptions::default()),
            Err(EncodeError::NoProfile("Commodore 64".to_owned()))
        );
        assert!(matches!(
            encode_sprite("no-such-machine", art.pixels(), &SpriteOptions::default()),
            Err(EncodeError::Lint(Error::UnknownMachine(_)))
        ));
    }
}
