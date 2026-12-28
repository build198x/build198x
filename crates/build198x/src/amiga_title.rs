//! A program that shows an IFF picture on an Amiga while the next one loads.
//!
//! The routine is `amiga_title.asm`. [`CODE`] is that file assembled, so a change
//! there means assembling it again and updating the offsets below.

use crate::basic::Error;
use crate::format::ilbm;

/// Viewmode bits an ILBM's `CAMG` chunk shares with a `NewScreen`.
const HAM: u32 = 0x0800;
const HALF_BRITE: u32 = 0x0080;

/// AmigaDOS's names for the parts of a program file.
const HUNK_HEADER: u32 = 0x3f3;
const HUNK_CODE: u32 = 0x3e9;
const HUNK_END: u32 = 0x3f2;

/// The program, for an ILBM that fills a standard screen.
///
/// # Errors
/// Refuses a file that isn't an ILBM, and a picture an Amiga without AGA can't show or that
/// isn't a screen wide.
pub fn program(picture: &[u8]) -> Result<Vec<u8>, Error> {
    let picture = ilbm::decode_planar(picture).map_err(|e| {
        Error::input(
            0,
            format!("the loading screen can't be read as an IFF ILBM picture: {e}"),
        )
    })?;
    let screen = Screen::for_picture(&picture)?;

    let mut code = CODE.to_vec();
    let mut set = |at: usize, value: u16| code[at..at + 2].copy_from_slice(&value.to_be_bytes());
    for size in [WINDOW, SCREEN] {
        set(size, picture.width());
        set(size + 2, screen.height);
    }
    let planes = u16::from(picture.n_planes());
    set(SCREEN + 4, planes);
    set(MODE, screen.mode);
    set(PLANES, planes - 1);
    set(ROWS, picture.height() - 1);
    set(LONGS, picture.width() / 32 - 1);
    for (index, colour) in picture.palette().iter().take(32).enumerate() {
        let [r, g, b] = colour.map(|part| u16::from(part >> 4));
        set(COLOURS + index * 2, r << 8 | g << 4 | b);
    }
    for index in 0..picture.n_planes() {
        code.extend(picture.plane(index).unwrap_or_default());
    }

    // One hunk, number 0. The code finds everything from where it is, so
    // there is nothing to fix up.
    let longs = (code.len() / 4) as u32;
    let mut file = Vec::with_capacity(code.len() + 36);
    for word in [HUNK_HEADER, 0, 1, 0, 0, longs, HUNK_CODE, longs] {
        file.extend(word.to_be_bytes());
    }
    file.extend(code);
    file.extend(HUNK_END.to_be_bytes());
    Ok(file)
}

/// The screen a picture needs.
#[derive(Debug, PartialEq, Eq)]
struct Screen {
    /// A PAL screen's height, so nothing shows below a shorter picture.
    height: u16,
    mode: u16,
}

impl Screen {
    fn for_picture(picture: &ilbm::Planar) -> Result<Self, Error> {
        let (width, height, planes) = (picture.width(), picture.height(), picture.n_planes());
        let refuse = |why: String| Err(Error::input(0, format!("the loading screen {why}")));
        let hires = width == 640;
        if width != 320 && !hires || !(1..=512).contains(&height) {
            return refuse(format!(
                "is {width}x{height}; use one 320 or 640 wide and up to 256 high, or 512 interlaced"
            ));
        }
        // Some programs leave out the mode, so the size and planes count too.
        let ham = picture.camg() & HAM != 0;
        if planes > if hires { 4 } else { 6 } || ham && (hires || planes != 6) {
            return refuse(format!(
                "has {planes} bitplanes{}, which an Amiga without AGA can't show at this width",
                if ham { " in HAM" } else { "" }
            ));
        }
        if picture.palette().is_empty() {
            return refuse("has no palette".to_owned());
        }
        let lace = height > 256 || picture.camg() & ilbm::CAMG_LACE != 0;
        let mut mode = 0;
        for (wanted, bit) in [
            (hires, ilbm::CAMG_HIRES),
            (lace, ilbm::CAMG_LACE),
            (ham, HAM),
            (planes == 6 && !ham, HALF_BRITE),
        ] {
            if wanted {
                mode |= bit as u16;
            }
        }
        Ok(Self {
            height: if lace { 512 } else { 256 },
            mode,
        })
    }
}

/// Where the routine keeps each value the build sets. A size is a width, then a height.
const WINDOW: usize = 222;
const SCREEN: usize = 270;
const MODE: usize = 278;
const PLANES: usize = 298;
const ROWS: usize = 300;
const LONGS: usize = 302;
const COLOURS: usize = 304;

/// The routine. The bitplanes follow it.
const CODE: [u8; 368] = [
    0x48, 0xe7, 0x3f, 0x3e, 0x2c, 0x78, 0x00, 0x04, 0x43, 0xfa, 0x00, 0xac, 0x70, 0x00, 0x4e, 0xae,
    0xfd, 0xd8, 0x2e, 0x00, 0x67, 0x00, 0x00, 0x98, 0x43, 0xfa, 0x00, 0xae, 0x70, 0x00, 0x4e, 0xae,
    0xfd, 0xd8, 0x2c, 0x00, 0x67, 0x00, 0x00, 0x88, 0x2c, 0x47, 0x41, 0xfa, 0x00, 0xde, 0x4e, 0xae,
    0xff, 0x3a, 0x4a, 0x80, 0x67, 0x78, 0x28, 0x40, 0x2c, 0x46, 0x41, 0xec, 0x00, 0x2c, 0x43, 0xfa,
    0x00, 0xf0, 0x70, 0x20, 0x4e, 0xae, 0xff, 0x40, 0x2c, 0x78, 0x00, 0x04, 0x70, 0x0c, 0x22, 0x3c,
    0x00, 0x01, 0x00, 0x02, 0x4e, 0xae, 0xff, 0x3a, 0x2a, 0x00, 0x67, 0x22, 0x2c, 0x47, 0x41, 0xfa,
    0x00, 0x7a, 0x21, 0x4c, 0x00, 0x1e, 0x4e, 0xae, 0xff, 0x34, 0x4a, 0x80, 0x67, 0x10, 0x20, 0x40,
    0x22, 0x45, 0x70, 0x01, 0x72, 0x10, 0x74, 0x00, 0x76, 0x00, 0x4e, 0xae, 0xfe, 0xf2, 0x2c, 0x46,
    0x4e, 0xae, 0xff, 0x1c, 0x41, 0xfa, 0x00, 0xea, 0x45, 0xec, 0x00, 0xc0, 0x38, 0x3a, 0x00, 0x9c,
    0x22, 0x5a, 0x36, 0x3a, 0x00, 0x98, 0x26, 0x49, 0x34, 0x3a, 0x00, 0x94, 0x26, 0xd8, 0x51, 0xca,
    0xff, 0xfc, 0xd2, 0xec, 0x00, 0xb8, 0x51, 0xcb, 0xff, 0xee, 0x51, 0xcc, 0xff, 0xe4, 0x4c, 0xdf,
    0x7c, 0xfc, 0x70, 0x00, 0x4e, 0x75, 0x69, 0x6e, 0x74, 0x75, 0x69, 0x74, 0x69, 0x6f, 0x6e, 0x2e,
    0x6c, 0x69, 0x62, 0x72, 0x61, 0x72, 0x79, 0x00, 0x67, 0x72, 0x61, 0x70, 0x68, 0x69, 0x63, 0x73,
    0x2e, 0x6c, 0x69, 0x62, 0x72, 0x61, 0x72, 0x79, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0x18, 0x40, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x01, 0x0f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u16, height: u16, planes: u8, camg: u32) -> Vec<u8> {
        let image = ilbm::Ilbm {
            width,
            height,
            n_planes: planes,
            palette: vec![[0x12, 0x34, 0xff]; 1 << planes.min(5)],
            pixels: vec![1; usize::from(width) * usize::from(height)],
            camg,
            x_aspect: 10,
            y_aspect: 11,
        };
        ilbm::encode(&image, ilbm::Compression::ByteRun1).unwrap()
    }

    fn word(file: &[u8], at: usize) -> u16 {
        u16::from_be_bytes([file[32 + at], file[33 + at]])
    }

    #[test]
    fn a_picture_becomes_one_hunk() {
        let file = program(&picture(320, 200, 5, 0)).unwrap();
        let longs = (CODE.len() + 40 * 200 * 5) / 4;
        assert_eq!(file.len(), 32 + longs * 4 + 4);
        assert_eq!(file[20..24], (longs as u32).to_be_bytes());
        assert_eq!(file[28..32], (longs as u32).to_be_bytes());
        assert_eq!(file[file.len() - 4..], HUNK_END.to_be_bytes());
        for (at, value) in [
            (WINDOW, 320),
            (WINDOW + 2, 256),
            (SCREEN, 320),
            (SCREEN + 2, 256),
            (SCREEN + 4, 5),
            (MODE, 0),
            (PLANES, 4),
            (ROWS, 199),
            (LONGS, 9),
            (COLOURS, 0x13f),
            (COLOURS + 62, 0x13f),
        ] {
            assert_eq!(word(&file, at), value, "at {at}");
        }
        // Colour 1 everywhere: the first plane is set and the others are clear.
        let planes = &file[32 + CODE.len()..file.len() - 4];
        assert_eq!(planes[..8000], [0xff; 8000]);
        assert_eq!(planes[8000..], [0; 32_000]);
    }

    #[test]
    fn the_mode_comes_from_the_picture() {
        for (width, height, planes, camg, expected) in [
            (640, 256, 4, 0x8000, (256, 0x8000)),
            (640, 256, 4, 0, (256, 0x8000)),
            (320, 200, 5, 4, (512, 4)),
            (640, 512, 2, 0, (512, 0x8004)),
            (320, 256, 6, 0x800, (256, 0x800)),
            (320, 256, 6, 0, (256, 0x80)),
        ] {
            let file = program(&picture(width, height, planes, camg)).unwrap();
            assert_eq!((word(&file, SCREEN + 2), word(&file, MODE)), expected);
        }
    }

    #[test]
    fn a_picture_the_screen_could_not_show_is_refused() {
        for (width, height, planes, camg, why) in [
            (352, 283, 5, 0, "352x283"),
            (320, 600, 5, 0, "320x600"),
            (640, 256, 5, 0, "5 bitplanes"),
            (320, 256, 8, 0, "8 bitplanes"),
            (320, 256, 5, 0x800, "HAM"),
        ] {
            let refused = program(&picture(width, height, planes, camg)).unwrap_err();
            assert!(refused.message.contains(why), "{refused}");
        }
        assert!(program(b"not a picture").is_err());
        let mut plain = ilbm::decode(&picture(320, 256, 1, 0)).unwrap();
        plain.palette.clear();
        let plain = ilbm::encode(&plain, ilbm::Compression::None).unwrap();
        assert!(program(&plain).unwrap_err().message.contains("palette"));
    }
}
