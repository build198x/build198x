//! Reconstruct editable pixels from native tile data and palette selections.

use std::fmt::Write as _;

use image::{Rgba, RgbaImage};

use super::native::MapTile;
use super::{ErrorKind, Profile, Refusal, SpriteReport};
use crate::convert::normalise::MAX_PIXELS;

/// Decoded pattern banks and palette RAM for a supported tile machine.
pub struct NativeTiles {
    profile: Profile,
    patterns: Vec<[[u8; 8]; 8]>,
    codes: Vec<Vec<u8>>,
}

impl NativeTiles {
    /// Read the converter's complete pattern banks and palette RAM image.
    ///
    /// # Errors
    ///
    /// Returns a refusal for an unsupported machine or invalid native data.
    pub fn read(machine: &str, chr: &[u8], pal: &[u8]) -> Result<Self, Refusal> {
        let profile = Profile::for_machine(machine)
            .ok_or_else(|| Refusal::new(ErrorKind::Usage, machine, "unsupported tile machine"))?;
        let patterns = profile
            .layout
            .decode_patterns(
                chr,
                usize::from(profile.capacity) * usize::from(profile.banks),
            )
            .map_err(|reason| Refusal::new(ErrorKind::Input, ".chr", reason))?;
        let codes = profile
            .layout
            .decode_palettes(pal)
            .map_err(|reason| Refusal::new(ErrorKind::Input, ".pal", reason))?;
        Ok(Self {
            profile,
            patterns,
            codes,
        })
    }

    /// Write the decoded palette slots in the converter's declaration syntax.
    #[must_use]
    pub fn declarations(&self) -> String {
        let profile = self.profile;
        let slots = [
            (profile.background_prefix, profile.background_palettes),
            (profile.sprite_prefix, profile.sprite_palettes),
        ]
        .into_iter()
        .flat_map(|(prefix, count)| (0..count).map(move |index| (prefix, index)));
        let mut text = String::new();
        for ((prefix, index), codes) in slots.zip(&self.codes) {
            write!(text, "{prefix}{index}").expect("writing to String succeeds");
            for code in codes {
                write!(text, " ${code:02X}").expect("writing to String succeeds");
            }
            text.push('\n');
        }
        text
    }

    /// How many separate pattern banks the machine has. With one, backgrounds
    /// and sprites share it.
    #[must_use]
    pub fn banks(&self) -> u8 {
        self.profile.banks
    }

    fn check_tiles(&self, name: &str, tiles: &[MapTile]) -> Result<(), Refusal> {
        match tiles
            .iter()
            .find(|entry| usize::from(entry.tile) >= self.patterns.len())
        {
            Some(entry) => Err(Refusal::new(
                ErrorKind::Input,
                name,
                format!("tile {} is not in the pattern file", entry.tile),
            )),
            None => Ok(()),
        }
    }

    /// Rebuild a background screen using its native map and attributes.
    ///
    /// # Errors
    ///
    /// Returns a refusal for an invalid native map.
    pub fn screen(&self, name: &str, bytes: &[u8]) -> Result<RgbaImage, Refusal> {
        let (width, height) = self.profile.screen_size;
        let (tile_width, tile_height) = self.profile.tile_size;
        let entries = self
            .profile
            .layout
            .decode_map(bytes)
            .map_err(|reason| Refusal::new(ErrorKind::Input, name, reason))?;
        let mut image = RgbaImage::new(width, height);
        self.check_tiles(name, &entries)?;
        for (index, entry) in entries.into_iter().enumerate() {
            let (x, y) = grid_position(index as u32, width / tile_width, (tile_width, tile_height));
            self.paint(
                &mut image,
                (x, y),
                entry.tile,
                entry.palette,
                entry.flips,
                false,
            );
        }
        Ok(image)
    }

    /// Rebuild a block sheet. The headerless table needs the logical dimensions
    /// and the number of logical blocks across the desired PNG.
    ///
    /// # Errors
    ///
    /// Returns a refusal for invalid geometry or incomplete native records.
    pub fn blocks(
        &self,
        name: &str,
        bytes: &[u8],
        size: (u32, u32),
        columns: u32,
    ) -> Result<RgbaImage, Refusal> {
        let invalid = |reason| Refusal::new(ErrorKind::Input, name, reason);
        let (width, height) = size;
        let (rw, rh) = self.profile.region_size;
        if width == 0
            || height == 0
            || columns == 0
            || !width.is_multiple_of(rw)
            || !height.is_multiple_of(rh)
        {
            return Err(invalid(
                "block dimensions must be positive multiples of the palette region and columns must be positive",
            ));
        }
        let records_per_block = u64::from(width / rw) * u64::from(height / rh);
        let records = self
            .profile
            .layout
            .decode_blocks(bytes)
            .map_err(|reason| Refusal::new(ErrorKind::Input, name, reason))?;
        let count = records.len() as u64;
        let blocks = count / records_per_block;
        if count == 0
            || !count.is_multiple_of(records_per_block)
            || !blocks.is_multiple_of(u64::from(columns))
        {
            return Err(invalid(
                "block data does not fill a whole sheet with the given geometry",
            ));
        }
        let mut image = sheet(
            name,
            u64::from(columns) * u64::from(width),
            (blocks / u64::from(columns)).saturating_mul(u64::from(height)),
        )?;
        let (tw, th) = self.profile.tile_size;
        for (index, tiles) in records.into_iter().enumerate() {
            self.check_tiles(name, &tiles)?;
            let index = index as u32;
            let records_per_block = records_per_block as u32;
            let (bx, by) = grid_position(index / records_per_block, columns, size);
            let (rx, ry) = grid_position(index % records_per_block, width / rw, (rw, rh));
            for (tile_index, entry) in tiles.into_iter().enumerate() {
                let (tx, ty) = grid_position(tile_index as u32, rw / tw, (tw, th));
                self.paint(
                    &mut image,
                    (bx + rx + tx, by + ry + ty),
                    entry.tile,
                    entry.palette,
                    entry.flips,
                    false,
                );
            }
        }
        Ok(image)
    }

    /// Render a complete pattern bank as a 16-column tile sheet, using its
    /// first palette. Layout and palette choices require a separate map.
    ///
    /// # Errors
    ///
    /// Returns a refusal if the bank is outside the decoded pattern table.
    pub fn patterns(&self, bank: u8) -> Result<RgbaImage, Refusal> {
        if bank >= self.profile.banks {
            return Err(Refusal::new(
                ErrorKind::Usage,
                ".chr",
                "pattern bank does not exist",
            ));
        }
        let capacity = self.patterns.len() as u32 / u32::from(self.profile.banks);
        let (tw, th) = self.profile.tile_size;
        let mut image = RgbaImage::new(tw * 16, th * capacity.div_ceil(16));
        let sprite = bank != 0;
        let palette = if sprite {
            self.profile.first_sprite_palette
        } else {
            0
        };
        for tile in 0..capacity {
            let position = grid_position(tile, 16, (tw, th));
            let index = u32::from(bank) * capacity + tile;
            self.paint(
                &mut image,
                position,
                index as u16,
                palette,
                (false, false),
                sprite,
            );
        }
        Ok(image)
    }

    /// Rebuild a sprite sheet using the conversion report's placements.
    ///
    /// # Errors
    ///
    /// Returns a refusal if the given sheet or any of its placements are
    /// outside the report's bank, palette or cell geometry.
    pub fn sprites(&self, report: &SpriteReport, index: usize) -> Result<RgbaImage, Refusal> {
        let (sw, sh) = report.cell_size;
        let (tw, th) = self.profile.tile_size;
        let capacity = u32::from(self.profile.sprite_tiles);
        let base = u32::from(report.pattern_bank) * capacity;
        let stored = self.patterns.len() as u32;
        let slots = self.profile.sprite_palettes.max(1);
        let invalid = || {
            Refusal::new(
                ErrorKind::Input,
                "sprites",
                "invalid sprite placement or geometry",
            )
        };
        let source = report.sheets.get(index).ok_or_else(invalid)?;
        if sw != tw
            || ![th, th * 2].contains(&sh)
            || (report.pattern_bank != 1 && !self.profile.shared_tiles)
            || source.cells.is_empty()
        {
            return Err(invalid());
        }
        let mut width = 0;
        let mut height = 0;
        let rows = sh / th;
        for cell in &source.cells {
            let region = cell.region;
            let tile = u32::from(cell.tile);
            if (region.width, region.height) != (sw, sh)
                || tile + rows > capacity
                || base + tile + rows > stored
                || !tile.is_multiple_of(rows)
                || cell.palette >= slots
            {
                return Err(invalid());
            }
            width = width.max(u64::from(region.x) + u64::from(sw));
            height = height.max(u64::from(region.y) + u64::from(sh));
        }
        let mut image = sheet(&source.source, width, height)?;
        for cell in &source.cells {
            for row in 0..rows {
                let source_row = if cell.flip_vertical {
                    rows - 1 - row
                } else {
                    row
                };
                let tile = base + u32::from(cell.tile) + source_row;
                self.paint(
                    &mut image,
                    (cell.region.x, cell.region.y + row * th),
                    tile as u16,
                    self.profile.first_sprite_palette + cell.palette,
                    (cell.flip_horizontal, cell.flip_vertical),
                    true,
                );
            }
        }
        Ok(image)
    }

    fn paint(
        &self,
        image: &mut RgbaImage,
        (left, top): (u32, u32),
        tile: u16,
        palette: u8,
        (horizontal, vertical): (bool, bool),
        transparent: bool,
    ) {
        let palette = &self.codes[usize::from(palette)];
        let indices = &self.patterns[usize::from(tile)];
        for y in 0..8 {
            for x in 0..8 {
                let row = if vertical { 7 - y } else { y };
                let col = if horizontal { 7 - x } else { x };
                let index = usize::from(indices[row][col]);
                let pixel = if transparent && index == 0 {
                    Rgba([0, 0, 0, 0])
                } else {
                    let rgb = self.profile.colours[usize::from(palette[index])];
                    Rgba([rgb.r, rgb.g, rgb.b, 255])
                };
                image.put_pixel(left + x as u32, top + y as u32, pixel);
            }
        }
    }
}

fn grid_position(index: u32, columns: u32, (width, height): (u32, u32)) -> (u32, u32) {
    (index % columns * width, index / columns * height)
}

fn sheet(name: &str, width: u64, height: u64) -> Result<RgbaImage, Refusal> {
    if width.saturating_mul(height) > MAX_PIXELS {
        return Err(Refusal::new(
            ErrorKind::Input,
            name,
            format!("PNG is above the {MAX_PIXELS} pixel cap"),
        ));
    }
    Ok(RgbaImage::new(width as u32, height as u32))
}
