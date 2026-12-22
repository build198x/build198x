//! Adapt indexed artwork to Format198x's native codecs.

use format198x_nintendo_nes_tiles as nes;
use mediaspec198x::{PixelEncoding, TileAttributes, TileProfile};

use super::{Entry, RegionPalette};

#[derive(Clone, Copy)]
pub(super) enum Layout {
    Nes,
    #[cfg(test)]
    MasterSystem,
}

impl Layout {
    pub(super) fn from_profile(profile: &TileProfile) -> Option<Self> {
        match (profile.pixels, profile.map_entry_bytes, profile.attributes) {
            (PixelEncoding::PlanesPerTile { bits_per_pixel: 2 }, 1, TileAttributes::Quadrants) => {
                Some(Self::Nes)
            }
            _ => None,
        }
    }

    pub(super) fn patterns(
        self,
        background: &[Vec<u8>],
        sprites: &[Vec<u8>],
        capacity: u16,
        banks: u8,
    ) -> Result<Vec<u8>, String> {
        let bytes_per_tile = match self {
            Self::Nes => 16,
            #[cfg(test)]
            Self::MasterSystem => 32,
        };
        let bank_size = usize::from(capacity) * bytes_per_tile;
        let total = usize::from(banks) * bank_size;
        let mut bytes = Vec::with_capacity(total);
        for (offset, cells) in [(0, background), (bank_size, sprites)] {
            if cells.is_empty() {
                continue;
            }
            bytes.resize(offset, 0);
            for cell in cells {
                // A tall cell contains two consecutive whole tiles, top first.
                let (tiles, []) = cell.as_chunks::<64>() else {
                    return Err("expected whole 8x8 tiles".into());
                };
                for tile in tiles {
                    let rows = std::array::from_fn(|y| std::array::from_fn(|x| tile[y * 8 + x]));
                    match self {
                        Self::Nes => bytes
                            .extend(nes::encode_tile(&rows).map_err(|error| error.to_string())?),
                        #[cfg(test)]
                        Self::MasterSystem => {
                            use format198x_sega_master_system_tiles as sms;
                            bytes.extend(
                                sms::encode_tile(&rows).map_err(|error| error.to_string())?,
                            );
                        }
                    }
                }
            }
        }
        bytes.resize(total, 0);
        Ok(bytes)
    }

    pub(super) fn map(self, map: &[Entry], regions: &[RegionPalette]) -> Result<Vec<u8>, String> {
        match self {
            Self::Nes => {
                let mut tiles = [0; 960];
                let mut attributes = [[0; 16]; 15];
                if map.len() != tiles.len()
                    || regions.len() != attributes.len() * attributes[0].len()
                {
                    return Err("expected one complete NES nametable".into());
                }
                for (byte, entry) in tiles.iter_mut().zip(map) {
                    if entry.horizontal || entry.vertical {
                        return Err("NES nametables cannot flip tiles".into());
                    }
                    *byte = nes::encode_map_entry(entry.tile).map_err(|error| error.to_string())?;
                }
                for (attribute, region) in attributes.iter_mut().flatten().zip(regions) {
                    *attribute = region.palette;
                }
                nes::encode_nametable(&tiles, &attributes)
                    .map(Vec::from)
                    .map_err(|error| error.to_string())
            }
            #[cfg(test)]
            Self::MasterSystem => {
                use format198x_sega_master_system_tiles::MapEntry;
                if map.len() != regions.len() {
                    return Err("each Mode 4 map entry needs one palette".into());
                }
                let mut output = Vec::with_capacity(map.len() * 2);
                for (tile, region) in map.iter().zip(regions) {
                    let entry = MapEntry {
                        tile: tile.tile,
                        flip_horizontal: tile.horizontal,
                        flip_vertical: tile.vertical,
                        second_palette: region.palette == 1,
                        priority: false,
                    };
                    output.extend(entry.encode().map_err(|error| error.to_string())?);
                }
                Ok(output)
            }
        }
    }

    pub(super) fn blocks(
        self,
        map: &[Entry],
        regions: &[RegionPalette],
        columns: u32,
    ) -> Result<Vec<u8>, String> {
        match self {
            Self::Nes => {
                let mut bytes = Vec::with_capacity(regions.len() * 5);
                let columns = columns as usize;
                for region in regions {
                    let x = (region.region.x / 8) as usize;
                    let y = (region.region.y / 8) as usize;
                    let top = y * columns + x;
                    let bottom = top + columns;
                    let mut tiles = [0; 4];
                    for (tile, index) in tiles.iter_mut().zip([top, top + 1, bottom, bottom + 1]) {
                        *tile = nes::encode_map_entry(map[index].tile)
                            .map_err(|error| error.to_string())?;
                    }
                    bytes.extend(
                        nes::encode_block(tiles, region.palette)
                            .map_err(|error| error.to_string())?,
                    );
                }
                Ok(bytes)
            }
            #[cfg(test)]
            Self::MasterSystem => Err("this profile has no native block records".into()),
        }
    }

    pub(super) fn palettes(self, codes: &[Vec<u8>]) -> Result<Vec<u8>, String> {
        match self {
            Self::Nes => {
                let mut slots = [[0; 4]; 8];
                if codes.len() != slots.len() || codes.iter().any(|palette| palette.len() != 4) {
                    return Err("expected eight four-colour NES palettes".into());
                }
                for (slot, values) in slots.iter_mut().zip(codes) {
                    slot.copy_from_slice(values);
                }
                nes::encode_palettes(&slots)
                    .map(Vec::from)
                    .map_err(|error| error.to_string())
            }
            #[cfg(test)]
            Self::MasterSystem => Ok(codes.iter().flatten().copied().collect()),
        }
    }
}

impl Layout {
    pub(super) fn decode_patterns(
        self,
        bytes: &[u8],
        capacity: u16,
        banks: u8,
    ) -> Result<Vec<nes::Tile>, String> {
        match self {
            Self::Nes => {
                let expected = usize::from(capacity) * usize::from(banks) * 16;
                if bytes.len() != expected {
                    return Err(format!(
                        "expected {expected} bytes of CHR data, got {}",
                        bytes.len()
                    ));
                }
                let (tiles, _) = bytes.as_chunks::<16>();
                Ok(tiles.iter().map(nes::decode_tile).collect())
            }
            #[cfg(test)]
            Self::MasterSystem => Err("this layout does not decode pattern banks".into()),
        }
    }

    pub(super) fn decode_map(self, bytes: &[u8]) -> Result<Vec<(u16, u8)>, String> {
        match self {
            Self::Nes => {
                let data = bytes.try_into().map_err(|_| {
                    format!("expected a 1024-byte nametable, got {} bytes", bytes.len())
                })?;
                let (tiles, palettes) = nes::decode_nametable(data);
                Ok(tiles
                    .into_iter()
                    .enumerate()
                    .map(|(index, tile)| (u16::from(tile), palettes[index / 64][index % 32 / 2]))
                    .collect())
            }
            #[cfg(test)]
            Self::MasterSystem => Err("this layout does not decode nametables".into()),
        }
    }

    pub(super) fn decode_blocks(self, bytes: &[u8]) -> Result<Vec<([u16; 4], u8)>, String> {
        match self {
            Self::Nes => {
                let (records, remainder) = bytes.as_chunks::<5>();
                if !remainder.is_empty() {
                    return Err("expected complete five-byte block records".into());
                }
                records
                    .iter()
                    .map(|&record| {
                        let (tiles, palette) = nes::decode_block(record);
                        if palette > 3 {
                            return Err(format!("invalid block palette {palette}"));
                        }
                        Ok((tiles.map(u16::from), palette))
                    })
                    .collect()
            }
            #[cfg(test)]
            Self::MasterSystem => Err("this layout does not decode block records".into()),
        }
    }

    pub(super) fn decode_palettes(self, bytes: &[u8]) -> Result<Vec<Vec<u8>>, String> {
        match self {
            Self::Nes => {
                let data = bytes.try_into().map_err(|_| {
                    format!(
                        "expected a 32-byte palette image, got {} bytes",
                        bytes.len()
                    )
                })?;
                let colours = nes::decode_palettes(data);
                nes::encode_palettes(&colours).map_err(|error| error.to_string())?;
                Ok(colours.into_iter().map(Vec::from).collect())
            }
            #[cfg(test)]
            Self::MasterSystem => Err("this layout does not decode palette images".into()),
        }
    }
}
