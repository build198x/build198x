//! Reduces enlarged pixel art to one pixel per art pixel.
//!
//! Art often arrives bigger than it was drawn: exported at 400% from an
//! editor, or enlarged for sharing. Each art pixel is then a block of
//! identical image pixels. [`descale`] finds the blocks and keeps one pixel
//! from each, so the lint and the sprite encoder see the art at its real
//! size.
//!
//! The grid always starts at the top-left pixel, and every block is the same
//! size. A block that holds more than one colour means the image was
//! resampled, not enlarged by a whole number. It is refused by default. With
//! [`Mixed::MostCommon`], the block takes its most common colour instead,
//! never an average, so no new colour appears. Ties go to the colour found
//! first, reading across and then down.
//!
//! Colours and alpha are kept exactly. Snapping to a palette and making edges
//! opaque are other steps: the lint reports both, and the converter does the
//! first.

use std::collections::BTreeMap;

use crate::Pixels;

/// How to find the grid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Grid {
    /// The largest whole-number scale, the same across and down, at which
    /// every block holds one colour. Art whose own shapes all line up with a
    /// larger grid reads as bigger blocks, so pass [`Grid::Size`] when the
    /// art's size is known.
    #[default]
    Detect,
    /// Blocks this many image pixels wide and high.
    Scale { x: u32, y: u32 },
    /// The art's size: the image must be a whole multiple of it.
    Size { width: u32, height: u32 },
}

/// What to do with a block that holds more than one colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mixed {
    /// Refuse the image.
    #[default]
    Refuse,
    /// Keep the block's most common colour.
    MostCommon,
}

/// How to reduce an image.
#[derive(Clone, Copy, Debug, Default)]
pub struct DescaleOptions {
    pub grid: Grid,
    pub mixed: Mixed,
}

/// An image reduced to one pixel per art pixel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Descaled {
    pub width: u32,
    pub height: u32,
    /// Image pixels per art pixel, across and down.
    pub scale_x: u32,
    pub scale_y: u32,
    /// Blocks that held more than one colour and took their most common.
    pub mixed_blocks: u32,
    /// RGBA, four bytes a pixel, row by row.
    pub rgba: Vec<u8>,
}

/// Why an image couldn't be reduced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DescaleError {
    /// A pixel buffer isn't width × height × 4 bytes.
    BufferLength { expected: usize, found: usize },
    /// The image has no pixels, or a scale or size of zero was asked for.
    Empty,
    /// The image isn't a whole number of blocks of the asked-for scale, or a
    /// whole multiple of the asked-for size.
    NotWhole { width: u32, height: u32, grid: Grid },
    /// No scale larger than one fits every block: the image isn't enlarged,
    /// or was resampled.
    NotEnlarged { width: u32, height: u32 },
    /// Blocks hold more than one colour. `column` and `row` give the first,
    /// in art pixels, reading across and then down.
    Mixed {
        column: u32,
        row: u32,
        colours: u32,
        blocks: u32,
    },
}

impl DescaleError {
    /// A short name for the reason, as JSON gives it.
    #[must_use]
    pub const fn reason(&self) -> &'static str {
        match self {
            DescaleError::BufferLength { .. } => "buffer-length",
            DescaleError::Empty => "empty",
            DescaleError::NotWhole { .. } => "not-whole",
            DescaleError::NotEnlarged { .. } => "not-enlarged",
            DescaleError::Mixed { .. } => "mixed",
        }
    }

    /// The error as JSON object members, without the braces: `refused` (the
    /// [`reason`](Self::reason)), then its own data. The CLI's `--format
    /// json` and @build198x/web both use this, so they agree.
    #[must_use]
    pub fn json_fields(&self) -> String {
        let detail = match self {
            DescaleError::BufferLength { expected, found } => {
                format!(",\"expected\":{expected},\"found\":{found}")
            }
            DescaleError::Empty => String::new(),
            DescaleError::NotWhole {
                width,
                height,
                grid,
            } => {
                let asked = match grid {
                    Grid::Scale { x, y } => format!("\"scale\":[{x},{y}]"),
                    Grid::Size { width, height } => format!("\"size\":[{width},{height}]"),
                    Grid::Detect => "\"scale\":null".to_owned(),
                };
                format!(",\"width\":{width},\"height\":{height},{asked}")
            }
            DescaleError::NotEnlarged { width, height } => {
                format!(",\"width\":{width},\"height\":{height}")
            }
            DescaleError::Mixed {
                column,
                row,
                colours,
                blocks,
            } => format!(
                ",\"first\":{{\"column\":{column},\"row\":{row}}},\"colours\":{colours},\"blocks\":{blocks}"
            ),
        };
        format!("\"refused\":\"{}\"{detail}", self.reason())
    }
}

impl std::fmt::Display for DescaleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DescaleError::BufferLength { expected, found } => {
                write!(f, "expected {expected} bytes of RGBA, found {found}")
            }
            DescaleError::Empty => write!(f, "the image has no pixels"),
            DescaleError::NotWhole {
                width,
                height,
                grid: Grid::Scale { x, y },
            } => write!(f, "{width}x{height} isn't whole {x}x{y} blocks"),
            DescaleError::NotWhole {
                width,
                height,
                grid:
                    Grid::Size {
                        width: w,
                        height: h,
                    },
            } => write!(
                f,
                "{width}x{height} isn't a whole-number enlargement of {w}x{h}"
            ),
            DescaleError::NotWhole { width, height, .. } => {
                write!(f, "{width}x{height} isn't whole blocks")
            }
            DescaleError::NotEnlarged { width, height } => write!(
                f,
                "{width}x{height} isn't enlarged by a whole number: no block size larger than one \
                 pixel holds one colour each"
            ),
            DescaleError::Mixed {
                column,
                row,
                colours,
                blocks,
            } => {
                let plural = if *blocks == 1 { "" } else { "s" };
                write!(
                    f,
                    "{blocks} block{plural} hold more than one colour; the first, at art pixel \
                     {column},{row}, holds {colours}, so the image was resampled rather than \
                     enlarged by a whole number"
                )
            }
        }
    }
}

impl std::error::Error for DescaleError {}

/// Reduces `image` to one pixel per block of the grid `options` gives.
///
/// # Errors
///
/// A buffer of the wrong length; an empty image or a zero scale or size; an
/// image that isn't whole blocks of the asked-for grid; no grid larger than
/// one pixel when detecting; or blocks of more than one colour with
/// [`Mixed::Refuse`].
pub fn descale(image: Pixels<'_>, options: &DescaleOptions) -> Result<Descaled, DescaleError> {
    let (width, height) = (image.width, image.height);
    let expected = width as usize * height as usize * 4;
    if image.rgba.len() != expected {
        return Err(DescaleError::BufferLength {
            expected,
            found: image.rgba.len(),
        });
    }
    if width == 0 || height == 0 {
        return Err(DescaleError::Empty);
    }
    let pixel = |x: u32, y: u32| {
        let at = (y as usize * width as usize + x as usize) * 4;
        u32::from_be_bytes([
            image.rgba[at],
            image.rgba[at + 1],
            image.rgba[at + 2],
            image.rgba[at + 3],
        ])
    };

    let not_whole = |grid| DescaleError::NotWhole {
        width,
        height,
        grid,
    };
    let (scale_x, scale_y) = match options.grid {
        Grid::Detect => {
            let scale = detect(width, height, pixel);
            if scale == 1 {
                return Err(DescaleError::NotEnlarged { width, height });
            }
            (scale, scale)
        }
        Grid::Scale { x, y } => {
            if x == 0 || y == 0 {
                return Err(DescaleError::Empty);
            }
            if width % x != 0 || height % y != 0 {
                return Err(not_whole(options.grid));
            }
            (x, y)
        }
        Grid::Size {
            width: w,
            height: h,
        } => {
            if w == 0 || h == 0 {
                return Err(DescaleError::Empty);
            }
            if width % w != 0 || height % h != 0 {
                return Err(not_whole(options.grid));
            }
            (width / w, height / h)
        }
    };

    let (out_w, out_h) = (width / scale_x, height / scale_y);
    let mut rgba = Vec::with_capacity(out_w as usize * out_h as usize * 4);
    let mut mixed: Option<(u32, u32, u32)> = None;
    let mut mixed_blocks = 0u32;
    for row in 0..out_h {
        for column in 0..out_w {
            let (x0, y0) = (column * scale_x, row * scale_y);
            let first = pixel(x0, y0);
            let uniform =
                (y0..y0 + scale_y).all(|y| (x0..x0 + scale_x).all(|x| pixel(x, y) == first));
            let colour = if uniform {
                first
            } else {
                // Count each colour and where it first appears, so ties go
                // to the first in reading order.
                let mut counts: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
                let mut order = 0u32;
                for y in y0..y0 + scale_y {
                    for x in x0..x0 + scale_x {
                        counts.entry(pixel(x, y)).or_insert((0, order)).0 += 1;
                        order += 1;
                    }
                }
                mixed_blocks += 1;
                let colours = u32::try_from(counts.len()).unwrap_or(u32::MAX);
                mixed.get_or_insert((column, row, colours));
                counts
                    .into_iter()
                    .max_by(|(_, (a, a_first)), (_, (b, b_first))| {
                        a.cmp(b).then(b_first.cmp(a_first))
                    })
                    .map_or(first, |(colour, _)| colour)
            };
            rgba.extend_from_slice(&colour.to_be_bytes());
        }
    }

    if let Some((column, row, colours)) = mixed
        && options.mixed == Mixed::Refuse
    {
        return Err(DescaleError::Mixed {
            column,
            row,
            colours,
            blocks: mixed_blocks,
        });
    }
    Ok(Descaled {
        width: out_w,
        height: out_h,
        scale_x,
        scale_y,
        mixed_blocks,
        rgba,
    })
}

/// The largest scale, the same across and down, at which every block holds
/// one colour. Every run of one colour, along a row or down a column, starts
/// at a multiple of the block size and is a whole number of blocks long, so
/// the scale is the greatest common divisor of the run lengths in both
/// directions. One means no larger scale fits.
fn detect(width: u32, height: u32, pixel: impl Fn(u32, u32) -> u32) -> u32 {
    let mut scale = 0;
    for y in 0..height {
        let mut run = 1;
        for x in 1..width {
            if pixel(x, y) == pixel(x - 1, y) {
                run += 1;
            } else {
                scale = gcd(scale, run);
                run = 1;
            }
        }
        scale = gcd(scale, run);
        if scale == 1 {
            return 1;
        }
    }
    for x in 0..width {
        let mut run = 1;
        for y in 1..height {
            if pixel(x, y) == pixel(x, y - 1) {
                run += 1;
            } else {
                scale = gcd(scale, run);
                run = 1;
            }
        }
        scale = gcd(scale, run);
        if scale == 1 {
            return 1;
        }
    }
    scale
}

const fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: [u8; 4] = [194, 0, 0, 255];
    const K: [u8; 4] = [0, 0, 0, 255];
    const W: [u8; 4] = [194, 194, 194, 255];
    const CLEAR: [u8; 4] = [0, 0, 0, 0];

    /// A 3 × 2 picture: red, black, white over black, clear, red.
    fn art() -> Vec<[u8; 4]> {
        vec![R, K, W, K, CLEAR, R]
    }

    fn enlarge(art: &[[u8; 4]], w: u32, sx: u32, sy: u32) -> (Vec<u8>, u32, u32) {
        let h = u32::try_from(art.len()).unwrap() / w;
        let mut rgba = Vec::new();
        for y in 0..h * sy {
            for x in 0..w * sx {
                rgba.extend(art[((y / sy) * w + x / sx) as usize]);
            }
        }
        (rgba, w * sx, h * sy)
    }

    fn run(
        rgba: &[u8],
        width: u32,
        height: u32,
        grid: Grid,
        mixed: Mixed,
    ) -> Result<Descaled, DescaleError> {
        descale(
            Pixels {
                width,
                height,
                rgba,
            },
            &DescaleOptions { grid, mixed },
        )
    }

    fn flat(art: &[[u8; 4]]) -> Vec<u8> {
        art.concat()
    }

    #[test]
    fn detects_a_whole_number_enlargement_and_keeps_every_colour() {
        let (rgba, w, h) = enlarge(&art(), 3, 4, 4);
        let out = run(&rgba, w, h, Grid::Detect, Mixed::Refuse).unwrap();
        assert_eq!(
            (out.width, out.height, out.scale_x, out.scale_y),
            (3, 2, 4, 4)
        );
        assert_eq!(out.rgba, flat(&art()));
        assert_eq!(out.mixed_blocks, 0);
    }

    #[test]
    fn art_at_its_own_size_is_not_enlarged() {
        let rgba = flat(&art());
        assert_eq!(
            run(&rgba, 3, 2, Grid::Detect, Mixed::Refuse),
            Err(DescaleError::NotEnlarged {
                width: 3,
                height: 2
            })
        );
    }

    #[test]
    fn detection_uses_one_scale_across_and_down() {
        // Enlarged 4 across and 2 down: detection finds 2 for both.
        let (rgba, w, h) = enlarge(&art(), 3, 4, 2);
        let out = run(&rgba, w, h, Grid::Detect, Mixed::Refuse).unwrap();
        assert_eq!(
            (out.scale_x, out.scale_y, out.width, out.height),
            (2, 2, 6, 2)
        );
        // An explicit scale undoes it exactly.
        let out = run(&rgba, w, h, Grid::Scale { x: 4, y: 2 }, Mixed::Refuse).unwrap();
        assert_eq!(out.rgba, flat(&art()));
    }

    #[test]
    fn a_known_size_sets_the_scale() {
        let (rgba, w, h) = enlarge(&art(), 3, 5, 5);
        let out = run(
            &rgba,
            w,
            h,
            Grid::Size {
                width: 3,
                height: 2,
            },
            Mixed::Refuse,
        )
        .unwrap();
        assert_eq!((out.scale_x, out.scale_y), (5, 5));
        assert_eq!(out.rgba, flat(&art()));
        // The art's own size is a scale of one: a copy.
        let rgba = flat(&art());
        let out = run(
            &rgba,
            3,
            2,
            Grid::Size {
                width: 3,
                height: 2,
            },
            Mixed::Refuse,
        )
        .unwrap();
        assert_eq!(out.rgba, rgba);
    }

    #[test]
    fn a_size_or_scale_that_does_not_divide_is_refused() {
        let (rgba, w, h) = enlarge(&art(), 3, 4, 4);
        let grid = Grid::Size {
            width: 5,
            height: 2,
        };
        assert_eq!(
            run(&rgba, w, h, grid, Mixed::Refuse),
            Err(DescaleError::NotWhole {
                width: 12,
                height: 8,
                grid
            })
        );
        let grid = Grid::Scale { x: 5, y: 4 };
        assert!(matches!(
            run(&rgba, w, h, grid, Mixed::Refuse),
            Err(DescaleError::NotWhole { .. })
        ));
    }

    #[test]
    fn a_resampled_block_is_refused_or_takes_its_most_common_colour() {
        let (mut rgba, w, h) = enlarge(&art(), 3, 4, 4);
        // One pixel of the first block (red) turned white, as a blur would.
        rgba[0..4].copy_from_slice(&W);
        let grid = Grid::Scale { x: 4, y: 4 };
        assert_eq!(
            run(&rgba, w, h, grid, Mixed::Refuse),
            Err(DescaleError::Mixed {
                column: 0,
                row: 0,
                colours: 2,
                blocks: 1
            })
        );
        let out = run(&rgba, w, h, grid, Mixed::MostCommon).unwrap();
        assert_eq!(out.rgba, flat(&art()));
        assert_eq!(out.mixed_blocks, 1);
        // Detection can't see through the stray pixel.
        assert!(matches!(
            run(&rgba, w, h, Grid::Detect, Mixed::MostCommon),
            Err(DescaleError::NotEnlarged { .. })
        ));
    }

    #[test]
    fn a_tie_goes_to_the_colour_found_first() {
        // A 2 × 2 block, half white then half red: white comes first.
        let rgba = flat(&[W, W, R, R]);
        let out = run(&rgba, 2, 2, Grid::Scale { x: 2, y: 2 }, Mixed::MostCommon).unwrap();
        assert_eq!(out.rgba, W.to_vec());
        let rgba = flat(&[R, W, W, R]);
        let out = run(&rgba, 2, 2, Grid::Scale { x: 2, y: 2 }, Mixed::MostCommon).unwrap();
        assert_eq!(out.rgba, R.to_vec());
    }

    #[test]
    fn alpha_is_kept_exactly() {
        let half = [194, 0, 0, 128];
        let (rgba, w, h) = enlarge(&[half, K], 2, 3, 3);
        let out = run(&rgba, w, h, Grid::Detect, Mixed::Refuse).unwrap();
        assert_eq!(out.rgba, flat(&[half, K]));
    }

    #[test]
    fn bad_input_is_an_error() {
        assert_eq!(
            run(&[0; 10], 2, 2, Grid::Detect, Mixed::Refuse),
            Err(DescaleError::BufferLength {
                expected: 16,
                found: 10
            })
        );
        assert_eq!(
            run(&[], 0, 0, Grid::Detect, Mixed::Refuse),
            Err(DescaleError::Empty)
        );
        let rgba = flat(&art());
        assert_eq!(
            run(&rgba, 3, 2, Grid::Scale { x: 0, y: 1 }, Mixed::Refuse),
            Err(DescaleError::Empty)
        );
    }

    #[test]
    fn json_names_the_reason_and_its_data() {
        let e = DescaleError::Mixed {
            column: 1,
            row: 2,
            colours: 3,
            blocks: 4,
        };
        assert_eq!(
            e.json_fields(),
            r#""refused":"mixed","first":{"column":1,"row":2},"colours":3,"blocks":4"#
        );
        let e = DescaleError::NotWhole {
            width: 12,
            height: 8,
            grid: Grid::Size {
                width: 5,
                height: 2,
            },
        };
        assert_eq!(
            e.json_fields(),
            r#""refused":"not-whole","width":12,"height":8,"size":[5,2]"#
        );
    }
}
