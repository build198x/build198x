//! PNG and palette I/O for the opt-in Dash emulator acceptance script.

use std::error::Error;
use std::io::{self, Read, Write};

use image::RgbaImage;
use mediaspec198x::nintendo_nes::MACHINE;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [mode] if mode == "palette" => {
            let palette = MACHINE.default_palette().ok_or("missing NES palette")?;
            let mut out = io::stdout().lock();
            for pixel in palette.colours {
                out.write_all(&[pixel.r, pixel.g, pixel.b])?;
            }
        }
        [mode, width, height, path] if mode == "write" => {
            let mut pixels = Vec::new();
            io::stdin().lock().read_to_end(&mut pixels)?;
            RgbaImage::from_raw(width.parse()?, height.parse()?, pixels)
                .ok_or("RGBA data does not match the PNG dimensions")?
                .save(path)?;
        }
        [mode, expected, captured] if mode == "compare" => {
            let expected = image::open(expected)?.to_rgba8();
            let captured = image::open(captured)?.to_rgba8();
            if expected.dimensions() != captured.dimensions() {
                return Err(format!(
                    "capture dimensions {:?}, expected {:?}",
                    captured.dimensions(),
                    expected.dimensions()
                ).into());
            }
            let differences = expected.enumerate_pixels()
                .zip(captured.pixels())
                .filter(|&((_, _, want), got)| want != got);
            let mut differences = differences.peekable();
            if let Some(&((x, y, want), got)) = differences.peek() {
                return Err(format!(
                    "{} differing pixels. At ({x}, {y}): expected {:?}, captured {:?}",
                    differences.count(), want.0, got.0
                ).into());
            }
        }
        _ => return Err("usage: dash_acceptance_png palette | write <width> <height> <path> | compare <expected> <capture>".into()),
    }
    Ok(())
}
