//! Palette declarations, exact RGB matching, and the region tie-break.

use super::{ErrorKind, Input, NearestColour, Profile, Refusal, Region};
use image::{Rgba, RgbaImage};
use mediaspec198x::Rgb;

pub(super) struct Palettes {
    pub(super) codes: Vec<Vec<u8>>,
    background: Vec<Vec<Rgb>>,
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
        let background = codes
            .iter()
            .take(usize::from(profile.background_palettes))
            .map(|codes| {
                codes
                    .iter()
                    .map(|&code| profile.colours[usize::from(code)])
                    .collect()
            })
            .collect();
        Ok(Self { codes, background })
    }

    pub(super) fn choose(&self, input: &Input<'_>, region: Region) -> Result<u8, Refusal> {
        let all = (1 << self.background.len()) - 1;
        let mut candidates = all;
        for y in region.y..region.y + region.height {
            for x in region.x..region.x + region.width {
                let pixel = input.pixels.get_pixel(x, y);
                let rgb = pixel_rgb(pixel);
                let refusal =
                    |reason| Refusal::new(ErrorKind::Build, input.source, reason).at(x, y, region);
                if pixel[3] != 255 {
                    return Err(refusal("background pixels must be opaque"));
                }
                let matching = self
                    .background
                    .iter()
                    .enumerate()
                    .fold(0, |mask, (slot, colours)| {
                        mask | (u32::from(colours.contains(&rgb)) << slot)
                    });
                let valid = candidates & matching;
                if valid == 0 {
                    let mut error = if matching == 0 {
                        refusal("pixel colour is absent from the declared background palettes")
                    } else {
                        refusal("no single declared background palette covers this region")
                    };
                    error.nearest = self.nearest(rgb, if matching == 0 { all } else { candidates });
                    return Err(error);
                }
                candidates = valid;
            }
        }
        Ok(candidates.trailing_zeros() as u8)
    }

    pub(super) fn index_tile(&self, image: &RgbaImage, palette: u8, region: Region) -> Vec<u8> {
        let colours = &self.background[usize::from(palette)];
        let mut indices = Vec::with_capacity((region.width * region.height) as usize);
        for y in region.y..region.y + region.height {
            for x in region.x..region.x + region.width {
                let rgb = pixel_rgb(image.get_pixel(x, y));
                let index = colours
                    .iter()
                    .position(|&colour| colour == rgb)
                    .expect("the selected palette covers every pixel in the tile");
                indices.push(index as u8);
            }
        }
        indices
    }

    fn nearest(&self, rgb: Rgb, mask: u32) -> Option<NearestColour> {
        self.background
            .iter()
            .enumerate()
            .filter(|(slot, _)| mask & (1 << slot) != 0)
            .flat_map(|(slot, colours)| {
                self.codes[slot]
                    .iter()
                    .copied()
                    .zip(colours.iter().copied())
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
