//! Adapt indexed artwork to Format198x's native codecs.

use format198x_nintendo_nes_tiles as nes;
use format198x_sega_master_system_tiles as sms;
use mediaspec198x::{PixelEncoding, TileAttributes, TileProfile};

use super::{Entry, RegionPalette};

/// One tile of a decoded map or block.
pub(super) struct MapTile {
    pub(super) tile: u16,
    pub(super) palette: u8,
    pub(super) flips: (bool, bool),
}

/// Encode one map entry and its palette.
fn sms_entry(entry: Entry, palette: u8, priority: bool) -> Result<[u8; 2], String> {
    sms::MapEntry {
        tile: entry.tile,
        flip_horizontal: entry.horizontal,
        flip_vertical: entry.vertical,
        second_palette: palette == 1,
        priority,
    }
    .encode()
    .map_err(|error| error.to_string())
}

fn sms_tile(bytes: [u8; 2]) -> MapTile {
    let entry = sms::MapEntry::decode(bytes);
    MapTile {
        tile: entry.tile,
        palette: entry.second_palette.into(),
        flips: (entry.flip_horizontal, entry.flip_vertical),
    }
}

#[derive(Clone, Copy)]
pub(super) enum Layout {
    Nes,
    MasterSystem,
}

impl Layout {
    pub(super) fn from_profile(profile: &TileProfile) -> Option<Self> {
        match (profile.pixels, profile.map_entry_bytes, profile.attributes) {
            (PixelEncoding::PlanesPerTile { bits_per_pixel: 2 }, 1, TileAttributes::Quadrants) => {
                Some(Self::Nes)
            }
            (PixelEncoding::PlanesPerRow { bits_per_pixel: 4 }, 2, TileAttributes::InEntry) => {
                Some(Self::MasterSystem)
            }
            _ => None,
        }
    }

    /// Encode the background tiles from zero and the sprites from
    /// `sprite_base`, padded to `length` tiles when the file has a fixed size.
    pub(super) fn patterns(
        self,
        background: &[Vec<u8>],
        sprites: &[Vec<u8>],
        sprite_base: usize,
        length: Option<usize>,
    ) -> Result<Vec<u8>, String> {
        let sprite_count = sprites.iter().map(|cell| cell.len() / 64).sum::<usize>();
        // Only shared tiles have backgrounds beyond the sprites' first tile.
        let split = background.len().min(sprite_base);
        let blank = vec![0; 64];
        let padding = if sprite_count == 0 && length.is_none() {
            0
        } else {
            sprite_base - split
        };
        let cells = background[..split]
            .iter()
            .chain(std::iter::repeat_n(&blank, padding))
            .chain(sprites)
            .chain(&background[split..]);
        let mut bytes = Vec::new();
        for cell in cells {
            // A tall cell contains two consecutive whole tiles, top first.
            let (tiles, []) = cell.as_chunks::<64>() else {
                return Err("expected whole 8x8 tiles".into());
            };
            for tile in tiles {
                let rows = std::array::from_fn(|y| std::array::from_fn(|x| tile[y * 8 + x]));
                match self {
                    Self::Nes => {
                        bytes.extend(nes::encode_tile(&rows).map_err(|error| error.to_string())?);
                    }
                    Self::MasterSystem => {
                        bytes.extend(sms::encode_tile(&rows).map_err(|error| error.to_string())?);
                    }
                }
            }
        }
        if let Some(length) = length {
            bytes.resize(length * self.bytes_per_tile(), 0);
        }
        Ok(bytes)
    }

    const fn bytes_per_tile(self) -> usize {
        match self {
            Self::Nes => 16,
            Self::MasterSystem => 32,
        }
    }

    /// Whether a map entry can put its tile in front of sprites.
    pub(super) const fn has_front(self) -> bool {
        matches!(self, Self::MasterSystem)
    }

    /// Define a symbol in the syntax the machine's assemblers share.
    pub(super) fn symbol(self, name: &str, value: usize) -> String {
        match self {
            Self::Nes => format!("{name} = {value}\n"),
            Self::MasterSystem => format!("{name} equ {value}\n"),
        }
    }

    /// Encode a whole map. `front` marks tiles in front of sprites, and is
    /// empty when there are none.
    pub(super) fn map(
        self,
        map: &[Entry],
        regions: &[RegionPalette],
        front: &[bool],
    ) -> Result<Vec<u8>, String> {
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
            Self::MasterSystem => {
                if map.len() != regions.len() {
                    return Err("each Mode 4 map entry needs one palette".into());
                }
                let mut output = Vec::with_capacity(map.len() * 2);
                for (index, (entry, region)) in map.iter().zip(regions).enumerate() {
                    let priority = front.get(index) == Some(&true);
                    output.extend(sms_entry(*entry, region.palette, priority)?);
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
            Self::MasterSystem => {
                let mut bytes = Vec::with_capacity(regions.len() * 2);
                for region in regions {
                    let index = region.region.y / 8 * columns + region.region.x / 8;
                    bytes.extend(sms_entry(map[index as usize], region.palette, false)?);
                }
                Ok(bytes)
            }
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
            Self::MasterSystem => Ok(codes.iter().flatten().copied().collect()),
        }
    }
}

impl Layout {
    pub(super) fn decode_patterns(
        self,
        bytes: &[u8],
        capacity: usize,
    ) -> Result<Vec<nes::Tile>, String> {
        match self {
            Self::Nes => {
                let expected = capacity * self.bytes_per_tile();
                if bytes.len() != expected {
                    return Err(format!(
                        "expected {expected} bytes of CHR data, got {}",
                        bytes.len()
                    ));
                }
                let (tiles, _) = bytes.as_chunks::<16>();
                Ok(tiles.iter().map(nes::decode_tile).collect())
            }
            Self::MasterSystem => {
                let (tiles, remainder) = bytes.as_chunks::<32>();
                if tiles.is_empty() || !remainder.is_empty() || tiles.len() > capacity {
                    return Err(format!(
                        "expected 1 to {capacity} whole 32-byte tiles, got {} bytes",
                        bytes.len()
                    ));
                }
                Ok(tiles.iter().map(sms::decode_tile).collect())
            }
        }
    }

    pub(super) fn decode_map(self, bytes: &[u8]) -> Result<Vec<MapTile>, String> {
        match self {
            Self::Nes => {
                let data = bytes.try_into().map_err(|_| {
                    format!("expected a 1024-byte nametable, got {} bytes", bytes.len())
                })?;
                let (tiles, palettes) = nes::decode_nametable(data);
                Ok(tiles
                    .into_iter()
                    .enumerate()
                    .map(|(index, tile)| MapTile {
                        tile: tile.into(),
                        palette: palettes[index / 64][index % 32 / 2],
                        flips: (false, false),
                    })
                    .collect())
            }
            Self::MasterSystem => {
                let (entries, remainder) = bytes.as_chunks::<2>();
                if entries.len() != 32 * 24 || !remainder.is_empty() {
                    return Err(format!(
                        "expected a 1536-byte screen map, got {} bytes",
                        bytes.len()
                    ));
                }
                Ok(entries.iter().copied().map(sms_tile).collect())
            }
        }
    }

    pub(super) fn decode_blocks(self, bytes: &[u8]) -> Result<Vec<Vec<MapTile>>, String> {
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
                        Ok(tiles
                            .into_iter()
                            .map(|tile| MapTile {
                                tile: tile.into(),
                                palette,
                                flips: (false, false),
                            })
                            .collect())
                    })
                    .collect()
            }
            Self::MasterSystem => {
                let (entries, remainder) = bytes.as_chunks::<2>();
                if !remainder.is_empty() {
                    return Err("expected complete two-byte block records".into());
                }
                Ok(entries.iter().map(|&entry| vec![sms_tile(entry)]).collect())
            }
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
            Self::MasterSystem => {
                if bytes.len() != 32 {
                    return Err(format!(
                        "expected 32 bytes of colour RAM, got {}",
                        bytes.len()
                    ));
                }
                if let Some(colour) = bytes.iter().find(|&&colour| colour > 63) {
                    return Err(format!("colour ${colour:02X} is above $3F"));
                }
                Ok(bytes.chunks(16).map(Vec::from).collect())
            }
        }
    }
}
