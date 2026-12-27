use super::*;
use format198x_sega_master_system_tiles::{MapEntry, decode_tile};
use image::Rgba;

const SMS: &str = "sega-master-system";
/// Two palettes with no colour in common: 0 to 15, and 32 to 47.
const PALETTES: &str = "bg0 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15\n\
                        bg1 32 33 34 35 36 37 38 39 40 41 42 43 44 45 46 47";

/// The manual's colour RAM byte, %00BBGGRR, as even steps of each gun.
fn rgb(code: u32) -> Rgba<u8> {
    let gun = |shift: u32| (code >> shift & 3) as u8 * 85;
    Rgba([gun(0), gun(2), gun(4), 255])
}

fn project<'a>(inputs: &'a [Input<'a>], palettes: &'a str) -> Project<'a> {
    Project {
        machine: SMS,
        name: "art",
        palette_name: "art.palettes",
        palettes,
        inputs,
    }
}

fn screen<'a>(pixels: &'a RgbaImage) -> Input<'a> {
    Input {
        source: "stage.png",
        pixels,
        kind: InputKind::Screen("stage"),
    }
}

fn file<'a>(result: &'a AssetConversion, name: &str) -> &'a [u8] {
    &result
        .conversion
        .outputs
        .iter()
        .find(|file| file.name == name)
        .unwrap_or_else(|| panic!("no {name}"))
        .bytes
}

fn entry(map: &[u8], index: usize) -> MapEntry {
    MapEntry::decode([map[index * 2], map[index * 2 + 1]])
}

/// `count` different 8×8 tiles across a sheet or screen of `width` pixels.
fn distinct(width: u32, height: u32, count: u32, back: Rgba<u8>, ink: Rgba<u8>) -> RgbaImage {
    let mut image = RgbaImage::from_pixel(width, height, back);
    for tile in 0..count {
        let (x, y) = (tile % (width / 8) * 8, tile / (width / 8) * 8);
        // Fixed corners stop one tile from being another's flip.
        image.put_pixel(x, y, ink);
        image.put_pixel(x + 1, y, ink);
        image.put_pixel(x, y + 1, ink);
        for bit in 0..9 {
            if tile >> bit & 1 != 0 {
                image.put_pixel(x + 2 + bit % 3, y + 2 + bit / 3, ink);
            }
        }
    }
    image
}

#[test]
fn mode4_encodes_four_planes_and_reuses_both_flips_with_a_different_palette() {
    let mut art = RgbaImage::from_pixel(256, 192, rgb(0));
    art.put_pixel(0, 1, rgb(15));
    for y in 0..8 {
        for x in 8..16 {
            art.put_pixel(x, y, rgb(32));
        }
    }
    art.put_pixel(15, 6, rgb(47));
    let inputs = [screen(&art)];
    let result = convert_with_assets(&project(&inputs, PALETTES), &[], (8, 8)).expect("convert");
    let map = file(&result, "stage.nam");
    let patterns = file(&result, "art.chr");
    assert_eq!(result.conversion.report.background_tiles, 2);
    assert_eq!(result.conversion.report.inputs[0].regions[1].palette, 1);
    assert_eq!(map.len(), 32 * 24 * 2);
    assert_eq!(&map[..6], &[1, 0, 1, 0x0e, 0, 0]);
    let second = entry(map, 1);
    assert!(second.flip_horizontal && second.flip_vertical && second.second_palette);
    // Two tiles and nothing after them: the file holds only what is used.
    assert_eq!(patterns.len(), 64);
    assert_eq!(&patterns[36..40], &[0x80; 4]);
    let tile = decode_tile(patterns[32..64].try_into().expect("one tile"));
    assert_eq!(tile[1][0], 15);
    assert_eq!(file(&result, "art.pal").len(), 32);
    assert_eq!(file(&result, "art.pal")[16], 32);
}

#[test]
fn front_marks_set_priority_and_recolour_changes_only_the_shown_palette() {
    let mut art = RgbaImage::from_pixel(256, 192, rgb(32));
    art.put_pixel(8, 0, rgb(47));
    let mut mask = RgbaImage::new(256, 192);
    for y in 0..8 {
        for x in 8..16 {
            mask.put_pixel(x, y, Rgba([255; 4]));
        }
    }
    let marks = |kind| Asset {
        source: "mask.png",
        pixels: &mask,
        kind,
    };
    let assets = [
        marks(AssetKind::Front { screen: "stage" }),
        marks(AssetKind::Recolour {
            screen: "stage",
            palette: 0,
        }),
    ];
    let inputs = [screen(&art)];
    let result = convert_with_assets(&project(&inputs, PALETTES), &assets, (8, 8)).expect("masks");
    let map = file(&result, "stage.nam");
    let [plain, marked] = [entry(map, 0), entry(map, 1)];
    assert!(plain.second_palette && !plain.priority);
    assert!(!marked.second_palette && marked.priority);
    let patterns = file(&result, "art.chr");
    let start = usize::from(marked.tile) * 32;
    let tile = decode_tile(patterns[start..start + 32].try_into().expect("tile"));
    assert_eq!(tile[0][..2], [15, 0]);
}

/// Without the mask, palette zero would win the tie and change the indices.
#[test]
fn recolour_indexes_a_tile_by_the_palette_it_is_drawn_in() {
    let palettes = "bg0 0 21 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n\
                    bg1 0 63 1 2 3 21 5 6 7 8 9 10 11 12 13 14";
    let art = RgbaImage::from_pixel(256, 192, rgb(21));
    let mask = RgbaImage::from_pixel(256, 192, Rgba([255; 4]));
    let asset = Asset {
        source: "mask.png",
        pixels: &mask,
        kind: AssetKind::Recolour {
            screen: "stage",
            palette: 0,
        },
    };
    let inputs = [screen(&art)];
    let result = convert_with_assets(&project(&inputs, palettes), &[asset], (8, 8)).expect("mask");
    let first = entry(file(&result, "stage.nam"), 0);
    assert!(!first.second_palette);
    let patterns = file(&result, "art.chr");
    assert_eq!(
        decode_tile(patterns[32..64].try_into().expect("tile")),
        [[5; 8]; 8]
    );
}

#[test]
fn refuses_masks_that_do_not_mark_whole_tiles_of_a_known_screen() {
    let art = RgbaImage::from_pixel(256, 192, rgb(0));
    let inputs = [screen(&art)];
    let refuse = |pixels: &RgbaImage, kind| {
        let asset = Asset {
            source: "mask.png",
            pixels,
            kind,
        };
        convert_with_assets(&project(&inputs, PALETTES), &[asset], (8, 8)).expect_err("refused")
    };
    let front = AssetKind::Front { screen: "stage" };
    let mut mask = RgbaImage::new(256, 192);
    mask.put_pixel(9, 8, Rgba([255; 4]));
    let error = refuse(&mask, front);
    assert_eq!(error.pixel, Some((9, 8)));
    assert!(error.reason.contains("one colour"), "{error}");
    mask.put_pixel(9, 8, Rgba([255, 0, 0, 255]));
    assert!(refuse(&mask, front).reason.contains("white, black"));
    assert!(
        refuse(&RgbaImage::new(32, 24), front)
            .reason
            .contains("256x192")
    );
    let mask = RgbaImage::new(256, 192);
    for kind in [
        AssetKind::Front { screen: "other" },
        AssetKind::Recolour {
            screen: "stage",
            palette: 2,
        },
    ] {
        assert_eq!(refuse(&mask, kind).kind, ErrorKind::Usage);
    }
}

#[test]
fn the_nes_refuses_front_marks() {
    let art = RgbaImage::new(256, 240);
    let inputs = [screen(&art)];
    let asset = Asset {
        source: "mask.png",
        pixels: &art,
        kind: AssetKind::Front { screen: "stage" },
    };
    let mut project = project(&inputs, "");
    project.machine = "nintendo-nes";
    let error = convert_with_assets(&project, &[asset], (8, 8)).expect_err("no priority flag");
    assert_eq!(error.kind, ErrorKind::Usage);
    assert!(error.reason.contains("in front of sprites"), "{error}");
}

/// Convert `backgrounds` tiles, counting the blank one, beside 8×8 sprites.
fn share(backgrounds: u32, sprites: u32) -> Result<(AssetConversion, RgbaImage), Refusal> {
    let art = distinct(256, 192, backgrounds - 1, rgb(0), rgb(1));
    let sheet = distinct(sprites * 8, 8, sprites, Rgba([0; 4]), rgb(33));
    let inputs = [screen(&art)];
    let asset = Asset {
        source: "ghost.png",
        pixels: &sheet,
        kind: AssetKind::Sprites,
    };
    let result = convert_with_assets(&project(&inputs, PALETTES), &[asset], (8, 8))?;
    let native = NativeTiles::read(SMS, file(&result, "art.chr"), file(&result, "art.pal"))?;
    // Whatever moved in video RAM, both pictures must come back unchanged.
    assert_eq!(native.screen("stage", file(&result, "stage.nam"))?, art);
    let sprites = result.sprites.as_ref().expect("sprites");
    assert_eq!(native.sprites(sprites, 0)?, sheet);
    Ok((result, art))
}

#[test]
fn sprites_follow_the_background_when_both_fit_in_the_first_half() {
    let (result, _) = share(100, 156).expect("256 tiles");
    let sprites = result.sprites.as_ref().expect("sprites");
    assert_eq!((sprites.pattern_bank, sprites.tile_capacity), (0, 192));
    assert_eq!(sprites.sheets[0].cells[0].tile, 100);
    assert_eq!(file(&result, "art.chr").len(), 256 * 32);
    let include = String::from_utf8_lossy(file(&result, "art.inc"));
    for line in [
        "BG_TILE_COUNT equ 100\n",
        "SPRITE_TILE_COUNT equ 156\n",
        "TILE_BYTES equ 8192\n",
        "SPRITE_TILE_BANK equ 0\n",
        "SPRITE_GHOST_0 equ 100\n",
        "SPRITE_GHOST_155 equ 255\n",
    ] {
        assert!(include.contains(line), "no {line:?}");
    }
}

#[test]
fn sprites_move_to_the_second_half_and_spare_background_tiles_go_after_them() {
    let (result, _) = share(101, 156).expect("one more than the first half");
    let sprites = result.sprites.as_ref().expect("sprites");
    assert_eq!(sprites.pattern_bank, 1);
    assert_eq!(sprites.sheets[0].cells[0].tile, 0);
    assert_eq!(file(&result, "art.chr").len(), (256 + 156) * 32);

    let (result, _) = share(300, 148).expect("all 448 tiles");
    assert_eq!(file(&result, "art.chr").len(), 448 * 32);
    let map = file(&result, "stage.nam");
    assert_eq!(entry(map, 254).tile, 255);
    assert_eq!(entry(map, 255).tile, 256 + 148);
    assert_eq!(result.sprites.expect("sprites").tile_capacity, 148);
}

#[test]
fn refuses_backgrounds_and_sprites_that_cannot_share_video_memory() {
    assert_eq!(
        share(301, 148).expect_err("449 tiles").kind,
        ErrorKind::Build
    );
    // More than 192 sprite tiles only fit in the first half.
    share(56, 200).expect("256 tiles");
    assert_eq!(
        share(57, 200).expect_err("257 tiles").kind,
        ErrorKind::Build
    );
    let error = share(1, 256).expect_err("no blank tile");
    assert!(error.reason.contains("no room"), "{error}");
}

#[test]
fn tall_sprites_start_on_an_even_tile_and_never_use_flips() {
    let art = distinct(256, 192, 2, rgb(0), rgb(1));
    let mut sheet = RgbaImage::new(16, 16);
    sheet.put_pixel(0, 0, rgb(33));
    sheet.put_pixel(15, 0, rgb(33));
    let inputs = [screen(&art)];
    let asset = Asset {
        source: "ghost.png",
        pixels: &sheet,
        kind: AssetKind::Sprites,
    };
    let result =
        convert_with_assets(&project(&inputs, PALETTES), &[asset], (8, 16)).expect("tall sprites");
    // Three background tiles, then one blank so the pair starts evenly.
    let cells = &result.sprites.as_ref().expect("sprites").sheets[0].cells;
    assert_eq!([cells[0].tile, cells[1].tile], [4, 6]);
    assert!(cells.iter().all(|cell| !cell.flip_horizontal));
    assert_eq!(file(&result, "art.chr").len(), 8 * 32);
}

#[test]
fn blocks_are_map_entries_grouped_by_block_and_keep_their_flips() {
    let mut sheet = RgbaImage::from_pixel(32, 16, rgb(32));
    sheet.put_pixel(16, 0, rgb(33));
    sheet.put_pixel(31, 0, rgb(33));
    let asset = Asset {
        source: "heads.png",
        pixels: &sheet,
        kind: AssetKind::Blocks {
            name: "heads",
            size: Some((16, 16)),
        },
    };
    let result = convert_with_assets(&project(&[], PALETTES), &[asset], (8, 8)).expect("blocks");
    let records = file(&result, "heads.blk");
    assert_eq!(records.len(), 2 * 4 * 2);
    let [left, right] = [entry(records, 4), entry(records, 5)];
    assert_eq!((left.tile, right.tile), (1, 1));
    assert!(!left.flip_horizontal && right.flip_horizontal && left.second_palette);
    let native =
        NativeTiles::read(SMS, file(&result, "art.chr"), file(&result, "art.pal")).expect("read");
    let decoded = native
        .blocks("heads", records, (16, 16), 2)
        .expect("decode");
    assert_eq!(decoded, sheet);
}

#[test]
fn decode_refuses_maps_that_name_missing_tiles() {
    let pal: Vec<u8> = (0..32).collect();
    let native = NativeTiles::read(SMS, &[0; 64], &pal).expect("two tiles");
    let mut map = vec![0; 1536];
    map[2] = 2;
    let error = native.screen("stage.nam", &map).expect_err("tile 2");
    assert!(error.reason.contains("tile 2"), "{error}");
    for (chr, pal) in [(&[0; 33][..], &pal[..]), (&[], &pal), (&[0; 32], &[64; 32])] {
        assert!(NativeTiles::read(SMS, chr, pal).is_err());
    }
}
