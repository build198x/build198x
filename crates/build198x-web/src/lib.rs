//! Build198x in the browser: the image lint, through `wasm-bindgen`.
//!
//! ```js
//! import init, { lintImage, LintOptions } from '@build198x/web';
//! await init();
//! const options = new LintOptions();
//! options.setMask(maskRgba, 16, 16);
//! const findings = JSON.parse(lintImage('sinclair-zx-spectrum', rgba, 16, 16, options));
//! options.free();
//! ```
//!
//! `rgba` is four bytes a pixel, row by row, as a canvas's `getImageData`
//! gives it. The findings are the same JSON objects `build198x image lint
//! --format json` prints, without `path` and `message`: the page writes its
//! own explanation. The rules are in `build198x-image-lint`, which the CLI and
//! the converter share, so the browser can't disagree with either.

use build198x_image_lint::{Options, Pixels, lint};
use wasm_bindgen::prelude::*;

/// What to lint against, beyond the machine. Every setting is optional.
#[wasm_bindgen]
#[derive(Default)]
pub struct LintOptions {
    mode: Option<String>,
    palette: Option<String>,
    size: Option<(u32, u32)>,
    paper: Option<u8>,
    mask: Option<(Vec<u8>, u32, u32)>,
}

#[wasm_bindgen]
impl LintOptions {
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The screen mode, by name; the machine's first mode otherwise.
    #[wasm_bindgen(js_name = setMode)]
    pub fn set_mode(&mut self, mode: &str) {
        self.mode = Some(mode.to_owned());
    }

    /// The palette interpretation, by name; the machine's default otherwise.
    #[wasm_bindgen(js_name = setPalette)]
    pub fn set_palette(&mut self, palette: &str) {
        self.palette = Some(palette.to_owned());
    }

    /// The width and height the image must have.
    #[wasm_bindgen(js_name = setSize)]
    pub fn set_size(&mut self, width: u32, height: u32) {
        self.size = Some((width, height));
    }

    /// The palette index of the sprite's paper; black (0) otherwise. Every
    /// other colour is the sprite's shape, which the mask must cover.
    #[wasm_bindgen(js_name = setPaper)]
    pub fn set_paper(&mut self, index: u8) {
        self.paper = Some(index);
    }

    /// A mask as RGBA: on the Spectrum, black where the sprite covers the
    /// background and white where it shows through.
    #[wasm_bindgen(js_name = setMask)]
    pub fn set_mask(&mut self, rgba: Vec<u8>, width: u32, height: u32) {
        self.mask = Some((rgba, width, height));
    }
}

/// Lints an RGBA image against `machine` and returns the findings as a JSON
/// array, empty when the image passes.
///
/// # Errors
///
/// An unknown machine, mode, palette or paper; a machine the lint doesn't
/// support yet; a buffer that isn't `width × height × 4` bytes; or an empty
/// image.
#[wasm_bindgen(js_name = lintImage)]
pub fn lint_image(
    machine: &str,
    rgba: &[u8],
    width: u32,
    height: u32,
    options: &LintOptions,
) -> Result<String, JsError> {
    lint_json(machine, rgba, width, height, options).map_err(|e| JsError::new(&e.to_string()))
}

fn lint_json(
    machine: &str,
    rgba: &[u8],
    width: u32,
    height: u32,
    options: &LintOptions,
) -> Result<String, build198x_image_lint::Error> {
    let mask = options.mask.as_ref().map(|(rgba, width, height)| Pixels {
        width: *width,
        height: *height,
        rgba,
    });
    let options = Options {
        mode: options.mode.as_deref(),
        palette: options.palette.as_deref(),
        size: options.size,
        paper: options.paper,
        mask,
    };
    let findings = lint(
        machine,
        Pixels {
            width,
            height,
            rgba,
        },
        &options,
    )?;
    let objects: Vec<String> = findings
        .iter()
        .map(|f| format!("{{{}}}", f.json_fields()))
        .collect();
    Ok(format!("[{}]", objects.join(",")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZX: &str = "sinclair-zx-spectrum";

    fn black(width: u32, height: u32) -> Vec<u8> {
        [0, 0, 0, 255].repeat((width * height) as usize)
    }

    #[test]
    fn a_passing_image_gives_an_empty_array() {
        let json = lint_json(ZX, &black(8, 8), 8, 8, &LintOptions::new()).unwrap();
        assert_eq!(json, "[]");
    }

    #[test]
    fn findings_carry_the_same_fields_as_the_cli() {
        let mut options = LintOptions::new();
        options.set_size(16, 8);
        let json = lint_json(ZX, &black(8, 8), 8, 8, &options).unwrap();
        assert_eq!(
            json,
            r#"[{"rule":"size","cell":null,"width":8,"height":8,"expected":[16,8],"cell_width":8,"cell_height":8}]"#
        );
    }

    #[test]
    fn the_mask_and_paper_reach_the_lint() {
        let mut options = LintOptions::new();
        // A white mask over an all-black sprite on blue paper: every pixel is
        // shape, and none is covered.
        options.set_mask([194, 194, 194, 255].repeat(64), 8, 8);
        options.set_paper(1);
        let json = lint_json(ZX, &black(8, 8), 8, 8, &options).unwrap();
        assert_eq!(
            json,
            r#"[{"rule":"mask-gap","cell":{"column":0,"row":0},"pixels":64}]"#
        );
    }

    #[test]
    fn bad_input_is_an_error() {
        let mut options = LintOptions::new();
        assert!(lint_json("acorn-atom", &black(8, 8), 8, 8, &options).is_err());
        assert!(lint_json(ZX, &black(8, 8), 8, 9, &options).is_err());
        options.set_palette("nope");
        assert!(lint_json(ZX, &black(8, 8), 8, 8, &options).is_err());
    }
}
