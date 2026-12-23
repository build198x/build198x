//! Build198x in the browser: the image lint, the sprite encoder and the BASIC
//! builder, through `wasm-bindgen`.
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
//!
//! ```js
//! import { encodeSprite, spriteProfile, SpriteOptions } from '@build198x/web';
//! const profile = JSON.parse(spriteProfile('sinclair-zx-spectrum'));
//! const options = new SpriteOptions();
//! options.setMask(maskRgba, 16, 16);
//! const sprite = JSON.parse(encodeSprite('sinclair-zx-spectrum', rgba, 16, 16, options));
//! options.free();
//! ```
//!
//! `spriteProfile` gives an editor what it needs to draw within the
//! machine's limits. `encodeSprite` returns the findings when the art breaks
//! them, and otherwise the bytes `build198x image sprite` writes.
//!
//! ```js
//! import { descaleImage, DescaleOptions } from '@build198x/web';
//! const options = new DescaleOptions();
//! options.setSize(16, 16);
//! const result = JSON.parse(descaleImage(rgba, 64, 64, options));
//! options.free();
//! ```
//!
//! `descaleImage` reduces art that arrives enlarged, such as a 400% export,
//! to one pixel per art pixel, as `build198x image descale` does.
//!
//! ```js
//! import { buildBasic } from '@build198x/web';
//! const built = JSON.parse(buildBasic('acorn-bbc-micro', listing, 'train', false));
//! ```
//!
//! `buildBasic` turns a BASIC listing into the program the machine stores and
//! the file it loads, after the same lint `build198x basic` runs.

use build198x::basic::{self, Machine};
use build198x_image_lint::{
    DescaleError, DescaleOptions as Descale, EncodeError, Grid, Mixed, Options, Pixels,
    SpriteOptions as EncodeOptions, descale, encode_sprite, lint, mask_rules, sprite_profile,
};
use mediaspec198x::{
    PaletteModel, PixelEncoding, ShowThrough, SpriteColour, SpriteLayout, SpriteProfile,
};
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

/// What to encode, beyond the machine. Every setting is optional.
#[wasm_bindgen]
#[derive(Default)]
pub struct SpriteOptions {
    profile: Option<String>,
    palette: Option<String>,
    paper: Option<u8>,
    mask: Option<(Vec<u8>, u32, u32)>,
    frame: Option<(u32, u32)>,
}

#[wasm_bindgen]
impl SpriteOptions {
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The sprite profile, by name; the machine's first otherwise.
    #[wasm_bindgen(js_name = setProfile)]
    pub fn set_profile(&mut self, profile: &str) {
        self.profile = Some(profile.to_owned());
    }

    /// The palette interpretation, by name; the machine's default otherwise.
    #[wasm_bindgen(js_name = setPalette)]
    pub fn set_palette(&mut self, palette: &str) {
        self.palette = Some(palette.to_owned());
    }

    /// The palette index of the sprite's paper; black (0) otherwise.
    #[wasm_bindgen(js_name = setPaper)]
    pub fn set_paper(&mut self, index: u8) {
        self.paper = Some(index);
    }

    /// The mask as RGBA, the art's size.
    #[wasm_bindgen(js_name = setMask)]
    pub fn set_mask(&mut self, rgba: Vec<u8>, width: u32, height: u32) {
        self.mask = Some((rgba, width, height));
    }

    /// The width and height of one frame of a sheet; the whole image
    /// otherwise.
    #[wasm_bindgen(js_name = setFrame)]
    pub fn set_frame(&mut self, width: u32, height: u32) {
        self.frame = Some((width, height));
    }
}

/// Encodes RGBA sprite art for `machine` and returns JSON: `findings`, an
/// array the same as `lintImage` returns, and when it's empty,
/// `frame_width`, `frame_height` and `frames`, each frame with `bitmap`,
/// `mask` (`null` without one) and `attributes` as arrays of bytes.
///
/// # Errors
///
/// An unknown machine, profile, palette or paper; a profile the encoder
/// doesn't support yet; frames that don't fit the sheet; a buffer that isn't
/// `width × height × 4` bytes; or an empty image.
#[wasm_bindgen(js_name = encodeSprite)]
pub fn encode_sprite_js(
    machine: &str,
    rgba: &[u8],
    width: u32,
    height: u32,
    options: &SpriteOptions,
) -> Result<String, JsError> {
    encode_json(machine, rgba, width, height, options).map_err(|e| JsError::new(&e.to_string()))
}

fn encode_json(
    machine: &str,
    rgba: &[u8],
    width: u32,
    height: u32,
    options: &SpriteOptions,
) -> Result<String, EncodeError> {
    let mask = options.mask.as_ref().map(|(rgba, width, height)| Pixels {
        width: *width,
        height: *height,
        rgba,
    });
    let encode_options = EncodeOptions {
        profile: options.profile.as_deref(),
        palette: options.palette.as_deref(),
        paper: options.paper,
        mask,
        frame: options.frame,
    };
    let image = Pixels {
        width,
        height,
        rgba,
    };
    let bytes = |b: &[u8]| {
        let list: Vec<String> = b.iter().map(u8::to_string).collect();
        format!("[{}]", list.join(","))
    };
    match encode_sprite(machine, image, &encode_options) {
        Ok(sprite) => {
            let frames: Vec<String> = sprite
                .frames
                .iter()
                .map(|f| {
                    format!(
                        "{{\"bitmap\":{},\"mask\":{},\"attributes\":{}}}",
                        bytes(&f.bitmap),
                        f.mask.as_deref().map_or_else(|| "null".to_owned(), bytes),
                        bytes(&f.attributes)
                    )
                })
                .collect();
            Ok(format!(
                "{{\"findings\":[],\"frame_width\":{},\"frame_height\":{},\"frames\":[{}]}}",
                sprite.frame_width,
                sprite.frame_height,
                frames.join(",")
            ))
        }
        Err(EncodeError::Findings(findings)) => {
            let objects: Vec<String> = findings
                .iter()
                .map(|f| format!("{{{}}}", f.json_fields()))
                .collect();
            Ok(format!("{{\"findings\":[{}]}}", objects.join(",")))
        }
        Err(e) => Err(e),
    }
}

/// Describes `machine`'s sprite profile as JSON, for an editor: the profile's
/// axes, the screen mode's cell grid and pixel shape, the palette with its
/// colour numbers, and the colours a mask uses.
///
/// # Errors
///
/// An unknown machine or profile, a machine with no sprite profile, or one
/// whose rules the lint doesn't support yet.
#[wasm_bindgen(js_name = spriteProfile)]
pub fn sprite_profile_js(machine: &str, profile: Option<String>) -> Result<String, JsError> {
    profile_json(machine, profile.as_deref()).map_err(|e| JsError::new(&e))
}

fn profile_json(machine: &str, name: Option<&str>) -> Result<String, String> {
    let profile = sprite_profile(machine, name).map_err(|e| e.to_string())?;
    let spec = mediaspec198x::machine(machine).ok_or("unknown machine")?;
    let mode = spec
        .mode(profile.mode)
        .ok_or_else(|| format!("unknown mode `{}`", profile.mode))?;
    let unsupported = || {
        format!(
            "{} sprite `{}` isn't supported yet",
            spec.name, profile.name
        )
    };
    let rules = mask_rules(mode.constraint).ok_or_else(unsupported)?;
    let palette = spec.default_palette().ok_or_else(unsupported)?;
    let names = axis_names(profile).ok_or_else(unsupported)?;
    let indices = |list: &[u8]| {
        let list: Vec<String> = list.iter().map(u8::to_string).collect();
        format!("[{}]", list.join(","))
    };
    let optional = |n: Option<u16>| n.map_or_else(|| "null".to_owned(), |n| n.to_string());
    let cell = mode.cell.map_or_else(
        || "null".to_owned(),
        |c| format!("{{\"width\":{},\"height\":{}}}", c.width, c.height),
    );
    let colours: Vec<String> = palette
        .colours
        .iter()
        .map(|c| format!("\"#{:02x}{:02x}{:02x}\"", c.r, c.g, c.b))
        .collect();
    let fixed = matches!(spec.palette, PaletteModel::Fixed(_));
    Ok(format!(
        "{{\"machine\":\"{}\",\"name\":\"{}\",\"mode\":\"{}\",\
         \"width_step\":{},\"height_step\":{},\"max_width\":{},\"max_height\":{},\
         \"pixels\":{},\"colour\":\"{}\",\"show_through\":\"{}\",\"layout\":\"{}\",\
         \"cell\":{cell},\"pixel_aspect\":[{},{}],\
         \"palette\":{{\"name\":\"{}\",\"fixed\":{fixed},\"colours\":[{}]}},\
         \"see_through\":{},\"mask\":{{\"covers\":{},\"shows\":{}}}}}",
        spec.id,
        profile.name,
        profile.mode,
        profile.width_step,
        profile.height_step,
        optional(profile.max_width),
        optional(profile.max_height),
        names.pixels,
        names.colour,
        names.show_through,
        names.layout,
        mode.pixel_aspect.horizontal,
        mode.pixel_aspect.vertical,
        palette.name,
        colours.join(","),
        rules.see_through,
        indices(rules.covers),
        indices(rules.shows),
    ))
}

/// How to reduce enlarged art. Every setting is optional: without one, the
/// scale is found from the pixels and a block of more than one colour is
/// refused.
#[wasm_bindgen]
#[derive(Default)]
pub struct DescaleOptions {
    grid: Grid,
    mixed: Mixed,
}

#[wasm_bindgen]
impl DescaleOptions {
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The art's own size: the image must be a whole multiple of it.
    #[wasm_bindgen(js_name = setSize)]
    pub fn set_size(&mut self, width: u32, height: u32) {
        self.grid = Grid::Size { width, height };
    }

    /// Blocks this many image pixels wide and high.
    #[wasm_bindgen(js_name = setScale)]
    pub fn set_scale(&mut self, x: u32, y: u32) {
        self.grid = Grid::Scale { x, y };
    }

    /// Keep a mixed block's most common colour instead of refusing the image.
    #[wasm_bindgen(js_name = setMostCommon)]
    pub fn set_most_common(&mut self) {
        self.mixed = Mixed::MostCommon;
    }
}

/// Reduces enlarged RGBA art to one pixel per art pixel and returns JSON:
/// `width`, `height`, `scale` (`[x, y]`), `mixed_blocks` and `rgba` (an array
/// of bytes); or, when the image can't be reduced, `refused` with its reason
/// and data, the same as `build198x image descale --format json` prints.
///
/// # Errors
///
/// A buffer that isn't `width × height × 4` bytes, or a zero scale or size.
#[wasm_bindgen(js_name = descaleImage)]
pub fn descale_image(
    rgba: &[u8],
    width: u32,
    height: u32,
    options: &DescaleOptions,
) -> Result<String, JsError> {
    descale_json(rgba, width, height, options).map_err(|e| JsError::new(&e.to_string()))
}

fn descale_json(
    rgba: &[u8],
    width: u32,
    height: u32,
    options: &DescaleOptions,
) -> Result<String, DescaleError> {
    let options = Descale {
        grid: options.grid,
        mixed: options.mixed,
    };
    match descale(
        Pixels {
            width,
            height,
            rgba,
        },
        &options,
    ) {
        Ok(d) => {
            let bytes: Vec<String> = d.rgba.iter().map(u8::to_string).collect();
            Ok(format!(
                "{{\"width\":{},\"height\":{},\"scale\":[{},{}],\"mixed_blocks\":{},\"rgba\":[{}]}}",
                d.width,
                d.height,
                d.scale_x,
                d.scale_y,
                d.mixed_blocks,
                bytes.join(",")
            ))
        }
        Err(e @ (DescaleError::BufferLength { .. } | DescaleError::Empty)) => Err(e),
        Err(e) => Ok(format!("{{{}}}", e.json_fields())),
    }
}

/// A profile's axes as the JSON names `spriteProfile` gives them.
struct AxisNames {
    pixels: String,
    colour: &'static str,
    show_through: &'static str,
    layout: &'static str,
}

/// The JSON names of a profile's axes, or `None` if one is new to this
/// build, so the page never meets a value it doesn't know.
fn axis_names(profile: &SpriteProfile) -> Option<AxisNames> {
    let pixels = match profile.pixels {
        PixelEncoding::Packed { bits_per_pixel } => {
            format!("{{\"encoding\":\"packed\",\"bits_per_pixel\":{bits_per_pixel}}}")
        }
        _ => return None,
    };
    let colour = match profile.colour {
        SpriteColour::ScreenCells => "screen-cells",
        _ => return None,
    };
    let show_through = match profile.show_through {
        ShowThrough::Mask => "mask",
        _ => return None,
    };
    let layout = match profile.layout {
        SpriteLayout::SeparateBlocks => "separate-blocks",
        _ => return None,
    };
    Some(AxisNames {
        pixels,
        colour,
        show_through,
        layout,
    })
}

/// Builds a BASIC listing for `machine`, as `build198x basic` does, and returns
/// JSON.
///
/// A listing the machine's BASIC can store gives `program` (the bytes BASIC
/// stores), `file` (what it loads, in the format `extension` names), `lines`
/// and `autorun` (a line number or `null`). `findings` is what the lint says
/// about it, and is empty when it passes. The command refuses to build a
/// listing with findings; a page has a learner's typing, where the machine
/// wouldn't mind a line number that isn't lined up, so it gets both and
/// decides. Only `findings` is there when the listing can't be stored, with
/// the rule `unreadable` for the line at fault.
///
/// # Errors
///
/// A machine Build198x has no BASIC for.
#[wasm_bindgen(js_name = buildBasic)]
pub fn build_basic(
    machine: &str,
    source: &str,
    name: &str,
    autorun: bool,
) -> Result<String, JsError> {
    basic_json(machine, source, name, autorun).map_err(|e| JsError::new(&e))
}

fn basic_json(machine: &str, source: &str, name: &str, autorun: bool) -> Result<String, String> {
    let target = Machine::from_id(machine)
        .ok_or_else(|| format!("Build198x doesn't build BASIC for `{machine}`"))?;
    let finding = |line: usize, column: Option<usize>, rule: &str, message: &str| {
        format!(
            "{{\"line\":{line},\"column\":{},\"rule\":{},\"message\":{}}}",
            column.map_or_else(|| "null".to_owned(), |c| c.to_string()),
            json_string(rule),
            json_string(message)
        )
    };
    let unreadable = |e: &basic::Error| {
        format!(
            "{{\"findings\":[{}]}}",
            finding(e.line, None, "unreadable", &e.message)
        )
    };

    let findings: Vec<String> = match basic::lint::check(target, source) {
        Ok(found) => found
            .iter()
            .map(|f| finding(f.line, Some(f.column), f.rule, &f.message))
            .collect(),
        Err(e) => return Ok(unreadable(&e)),
    };
    let built = match basic::build(target, source, name, autorun) {
        Ok(built) => built,
        Err(e) => return Ok(unreadable(&e)),
    };
    let bytes = |b: &[u8]| {
        let list: Vec<String> = b.iter().map(u8::to_string).collect();
        format!("[{}]", list.join(","))
    };
    Ok(format!(
        "{{\"findings\":[{}],\"program\":{},\"file\":{},\"extension\":\"{}\",\"lines\":{},\"autorun\":{}}}",
        findings.join(","),
        bytes(&built.program),
        bytes(&built.bytes),
        target.extension(),
        built.lines,
        built
            .autorun
            .map_or_else(|| "null".to_owned(), |line| line.to_string()),
    ))
}

/// `text` as a JSON string, quotation marks included.
fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listing_becomes_its_stored_program_and_its_file() {
        let json = basic_json("commodore-c64", "10 END\n", "t", false).unwrap();
        assert_eq!(
            json,
            r#"{"findings":[],"program":[7,8,10,0,128,0,0,0],"file":[1,8,7,8,10,0,128,0,0,0],"extension":"prg","lines":1,"autorun":null}"#
        );
        let spectrum = basic_json("sinclair-zx-spectrum", "  10 STOP\n", "t", true).unwrap();
        assert!(spectrum.ends_with(r#""extension":"tap","lines":1,"autorun":10}"#));
        let bbc = basic_json("acorn-bbc-micro", "   10 END\n", "t", false).unwrap();
        assert!(
            bbc.starts_with(
                r#"{"findings":[],"program":[13,0,10,6,32,224,13,255],"file":[85,69,70"#
            ),
            "{bbc}"
        );
        let cpc = basic_json("amstrad-cpc", "10 CLS\n", "t", false).unwrap();
        assert!(
            cpc.starts_with(r#"{"findings":[],"program":[6,0,10,0,138,0,0,0],"file":[90,88,84"#),
            "{cpc}"
        );
    }

    #[test]
    fn a_listing_with_findings_still_gives_the_program_the_machine_would_store() {
        let json = basic_json("acorn-bbc-micro", "   10 PROC train\n", "t", false).unwrap();
        assert!(
            json.starts_with(r#"{"findings":[{"line":1,"column":11,"rule":"proc-name-gap","#),
            "{json}"
        );
        // The space is in there: BASIC stores the fault and only trips when it runs.
        assert!(
            json.contains(r#""program":[13,0,10,12,32,242,32,"#),
            "{json}"
        );
    }

    #[test]
    fn a_listing_typed_untidily_gives_the_program_its_tidy_form_does() {
        let program = |source: &str| {
            let json = basic_json("acorn-bbc-micro", source, "t", false).unwrap();
            json.split(r#""program":"#)
                .nth(1)
                .and_then(|rest| rest.split(']').next())
                .map(str::to_owned)
                .expect("a program")
        };
        let tidy = program("   10 CLS\n   15 PRINT\n   20 END\n");
        assert_eq!(program("10 CLS\n\n20 END\n15 P.\n"), tidy);
    }

    #[test]
    fn a_line_that_cannot_be_read_is_a_finding_with_its_line() {
        let json = basic_json("acorn-bbc-micro", "   10 CLS\nPRINT\n", "t", false).unwrap();
        assert!(
            json.starts_with(r#"{"findings":[{"line":2,"column":null,"rule":"unreadable","#),
            "{json}"
        );
        assert!(!json.contains("program"));
    }

    #[test]
    fn an_unknown_machine_is_an_error() {
        assert!(basic_json("acorn-atom", "10 END\n", "t", false).is_err());
    }

    #[test]
    fn json_strings_escape_what_json_needs_escaped() {
        assert_eq!(
            json_string("a\"b\\c\n\u{e9}"),
            "\"a\\\"b\\\\c\\u000a\u{e9}\""
        );
    }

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

    /// An 8 × 8 red arrow on black, as RGBA.
    fn arrow() -> Vec<u8> {
        let rows = [
            0b0001_0000u8,
            0b0001_1000,
            0b0001_1100,
            0b1111_1111,
            0b1111_1111,
            0b0001_1100,
            0b0001_1000,
            0b0001_0000,
        ];
        let mut rgba = Vec::new();
        for row in rows {
            for bit in 0..8 {
                let ink = row & (0x80 >> bit) != 0;
                rgba.extend(if ink {
                    [194, 0, 0, 255]
                } else {
                    [0, 0, 0, 255]
                });
            }
        }
        rgba
    }

    #[test]
    fn encoded_bytes_match_the_shared_encoder() {
        let json = encode_json(ZX, &arrow(), 8, 8, &SpriteOptions::new()).unwrap();
        assert_eq!(
            json,
            r#"{"findings":[],"frame_width":8,"frame_height":8,"frames":[{"bitmap":[16,24,28,255,255,28,24,16],"mask":null,"attributes":[2]}]}"#
        );
    }

    #[test]
    fn refused_art_returns_its_findings() {
        let mut art = arrow();
        art[0..4].copy_from_slice(&[194, 194, 0, 255]); // a yellow pixel
        let json = encode_json(ZX, &art, 8, 8, &SpriteOptions::new()).unwrap();
        assert_eq!(
            json,
            r#"{"findings":[{"rule":"cell-colours","cell":{"column":0,"row":0},"colours":[0,2,6]}]}"#
        );
    }

    #[test]
    fn frames_that_do_not_fit_are_an_error() {
        let mut options = SpriteOptions::new();
        options.set_frame(8, 4);
        assert!(encode_json(ZX, &arrow(), 8, 8, &options).is_err());
    }

    #[test]
    fn descaled_art_comes_back_as_bytes() {
        // The red arrow, each pixel a 2 × 2 block.
        let small = arrow();
        let mut big = Vec::new();
        for y in 0..16 {
            for x in 0..16 {
                let at = ((y / 2) * 8 + x / 2) * 4;
                big.extend_from_slice(&small[at..at + 4]);
            }
        }
        let mut options = DescaleOptions::new();
        options.set_size(8, 8);
        let json = descale_json(&big, 16, 16, &options).unwrap();
        let bytes: Vec<String> = small.iter().map(u8::to_string).collect();
        assert_eq!(
            json,
            format!(
                r#"{{"width":8,"height":8,"scale":[2,2],"mixed_blocks":0,"rgba":[{}]}}"#,
                bytes.join(",")
            )
        );
    }

    #[test]
    fn art_that_cannot_be_descaled_says_why() {
        let json = descale_json(&arrow(), 8, 8, &DescaleOptions::new()).unwrap();
        assert_eq!(json, r#"{"refused":"not-enlarged","width":8,"height":8}"#);
        let mut options = DescaleOptions::new();
        options.set_size(3, 3);
        let json = descale_json(&arrow(), 8, 8, &options).unwrap();
        assert_eq!(
            json,
            r#"{"refused":"not-whole","width":8,"height":8,"size":[3,3]}"#
        );
        assert!(descale_json(&arrow(), 8, 9, &DescaleOptions::new()).is_err());
        options.set_scale(0, 1);
        assert!(descale_json(&arrow(), 8, 8, &options).is_err());
    }

    #[test]
    fn the_profile_gives_an_editor_its_limits() {
        let json = profile_json(ZX, None).unwrap();
        for part in [
            r#""name":"software-masked""#,
            r#""width_step":8,"height_step":1"#,
            r#""pixels":{"encoding":"packed","bits_per_pixel":1}"#,
            r#""colour":"screen-cells","show_through":"mask","layout":"separate-blocks""#,
            r#""cell":{"width":8,"height":8},"pixel_aspect":[1,1]"#,
            r##""colours":["#000000","#0000c2""##,
            r#""see_through":false,"mask":{"covers":[0],"shows":[7,15]}"#,
        ] {
            assert!(json.contains(part), "{part} missing from {json}");
        }
        assert!(profile_json(ZX, Some("hardware")).is_err());
        assert!(profile_json("commodore-c64", None).is_err());
    }
}
