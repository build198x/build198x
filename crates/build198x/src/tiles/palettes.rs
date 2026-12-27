//! Palette declarations, exact RGB matching, and the region tie-break.

use super::{ErrorKind, NearestColour, Profile, Refusal, Region};
use image::{Rgba, RgbaImage};
use mediaspec198x::Rgb;

pub(super) struct Palettes {
    pub(super) codes: Vec<Vec<u8>>,
    rgb: Vec<Vec<Rgb>>,
    backgrounds: usize,
    first_sprite: usize,
}

pub(super) struct PaletteSet<'a> {
    codes: &'a [Vec<u8>],
    rgb: &'a [Vec<Rgb>],
    sprite: bool,
}

impl Palettes {
    pub(super) fn parse(name: &str, text: &str, profile: &Profile) -> Result<Self, Refusal> {
        let slots: Vec<_> = [
            (profile.background_prefix, profile.background_palettes),
            (profile.sprite_prefix, profile.sprite_palettes),
        ]
        .into_iter()
        .flat_map(|(prefix, count)| (0..count).map(move |i| format!("{prefix}{i}")))
        .collect();
        let mut declared = vec![None; slots.len()];
        for (line_no, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or_default();
            let mut words = line.split_whitespace();
            let Some(slot) = words.next() else { continue };
            let syntax = |reason| {
                Refusal::new(
                    ErrorKind::Input,
                    name,
                    format!("line {}: {reason}", line_no + 1),
                )
            };
            let index = slots
                .iter()
                .position(|known| known == slot)
                .ok_or_else(|| syntax(format!("unknown palette {slot:?}")))?;
            if declared[index].is_some() {
                return Err(syntax(format!("duplicate palette {slot}")));
            }
            let codes = words
                .map(|word| {
                    let code = colour_number(word)
                        .ok_or_else(|| syntax(format!("invalid colour number {word:?}")))?;
                    if usize::from(code) >= profile.colours.len() {
                        return Err(Refusal::new(
                            ErrorKind::Build,
                            name,
                            format!(
                                "line {}: {slot} colour {word} is outside the machine palette",
                                line_no + 1
                            ),
                        ));
                    }
                    Ok(code as u8)
                })
                .collect::<Result<Vec<_>, _>>()?;
            if codes.len() != usize::from(profile.colours_per_palette) {
                return Err(syntax(format!(
                    "{slot} needs {} colour numbers",
                    profile.colours_per_palette
                )));
            }
            declared[index] = Some(codes);
        }
        let codes = slots
            .iter()
            .zip(declared)
            .map(|(slot, codes)| {
                codes.ok_or_else(|| {
                    Refusal::new(ErrorKind::Input, name, format!("missing palette {slot}"))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        for (slot, values) in slots.iter().zip(&codes).skip(1) {
            for &index in profile.shared_indices {
                let index = usize::from(index);
                let expected = codes[0][index];
                if values[index] != expected {
                    return Err(Refusal::new(
                        ErrorKind::Build,
                        name,
                        format!(
                            "{slot} colour {index} must share the backdrop from {} (expected ${expected:02X}, got ${:02X})",
                            slots[0], values[index],
                        ),
                    ));
                }
            }
        }
        let rgb = codes
            .iter()
            .map(|codes| {
                codes
                    .iter()
                    .map(|&code| profile.colours[usize::from(code)])
                    .collect()
            })
            .collect();
        Ok(Self {
            codes,
            rgb,
            backgrounds: usize::from(profile.background_palettes),
            first_sprite: usize::from(profile.first_sprite_palette),
        })
    }

    pub(super) fn background(&self) -> PaletteSet<'_> {
        PaletteSet {
            codes: &self.codes[..self.backgrounds],
            rgb: &self.rgb[..self.backgrounds],
            sprite: false,
        }
    }

    pub(super) fn sprites(&self) -> PaletteSet<'_> {
        PaletteSet {
            codes: &self.codes[self.first_sprite..],
            rgb: &self.rgb[self.first_sprite..],
            sprite: true,
        }
    }
}

impl PaletteSet<'_> {
    /// Pick the first palette that covers the region, ignoring `except`.
    pub(super) fn choose(
        &self,
        source: &str,
        pixels: &RgbaImage,
        region: Region,
        except: Option<u8>,
    ) -> Result<u8, Refusal> {
        let all = ((1 << self.rgb.len()) - 1) & !except.map_or(0, |slot| 1 << slot);
        let mut candidates = all;
        for y in region.y..region.y + region.height {
            for x in region.x..region.x + region.width {
                let pixel = pixels.get_pixel(x, y);
                let rgb = pixel_rgb(pixel);
                let refusal =
                    |reason| Refusal::new(ErrorKind::Build, source, reason).at(x, y, region);
                match (self.sprite, pixel[3]) {
                    (_, 255) => {}
                    (true, 0) => continue,
                    (true, _) => {
                        return Err(refusal("sprite pixels must be opaque or fully transparent"));
                    }
                    (false, _) => return Err(refusal("background pixels must be opaque")),
                }
                let matching = self
                    .rgb
                    .iter()
                    .enumerate()
                    .fold(0, |mask, (slot, colours)| {
                        mask | (u32::from(colours[usize::from(self.sprite)..].contains(&rgb))
                            << slot)
                    });
                let valid = candidates & matching;
                if valid == 0 {
                    let reason = match (self.sprite, matching == 0) {
                        (true, true) => {
                            "opaque pixel colour is absent from the visible sprite palette entries"
                        }
                        (true, false) => "no single declared sprite palette covers this cell",
                        (false, true) => {
                            "pixel colour is absent from the declared background palettes"
                        }
                        (false, false) => {
                            "no single declared background palette covers this region"
                        }
                    };
                    let mut error = refusal(reason);
                    error.nearest = self.nearest(rgb, if matching == 0 { all } else { candidates });
                    return Err(error);
                }
                candidates = valid;
            }
        }
        Ok(candidates.trailing_zeros() as u8)
    }

    pub(super) fn index_tile(&self, image: &RgbaImage, palette: u8, region: Region) -> Vec<u8> {
        let colours = &self.rgb[usize::from(palette)];
        let first = usize::from(self.sprite);
        let mut indices = Vec::with_capacity((region.width * region.height) as usize);
        for y in region.y..region.y + region.height {
            for x in region.x..region.x + region.width {
                let pixel = image.get_pixel(x, y);
                if self.sprite && pixel[3] == 0 {
                    indices.push(0);
                    continue;
                }
                let rgb = pixel_rgb(pixel);
                let index = colours[first..]
                    .iter()
                    .position(|&colour| colour == rgb)
                    .expect("the selected palette covers every pixel in the tile");
                indices.push((first + index) as u8);
            }
        }
        indices
    }

    fn nearest(&self, rgb: Rgb, mask: u32) -> Option<NearestColour> {
        self.rgb
            .iter()
            .enumerate()
            .filter(|(slot, _)| mask & (1 << slot) != 0)
            .flat_map(|(slot, colours)| {
                self.codes[slot]
                    .iter()
                    .copied()
                    .zip(colours.iter().copied())
                    .skip(usize::from(self.sprite))
                    .map(move |(colour, rgb)| NearestColour {
                        palette: slot as u8,
                        colour,
                        rgb,
                    })
            })
            .min_by_key(|candidate| {
                let c = candidate.rgb;
                [
                    rgb.r.abs_diff(c.r),
                    rgb.g.abs_diff(c.g),
                    rgb.b.abs_diff(c.b),
                ]
                .map(|v| u32::from(v).pow(2))
                .into_iter()
                .sum::<u32>()
            })
    }
}

fn colour_number(word: &str) -> Option<u16> {
    if let Some(hex) = word.strip_prefix('$').or_else(|| word.strip_prefix("0x")) {
        u16::from_str_radix(hex, 16).ok()
    } else {
        word.parse().ok()
    }
}

fn pixel_rgb(pixel: &Rgba<u8>) -> Rgb {
    mediaspec198x::rgb(pixel[0], pixel[1], pixel[2])
}
