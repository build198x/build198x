# Lint an image against what a machine can show (#139)

**Status: done.** #141 and #143 merged; `@build198x/web` 0.1.0 published by hand on 2026-12-03. Amended the same day: the package now takes build198x's release version (step 5). Agreed with Steve on 2026-12-03: one shared
lint in Rust, used by a new `build198x image lint` command, by the
converter, and by a WebAssembly build published to npm as `@build198x/web`.
He chose "lint" over "check": a Code198x course stage already has a "check",
and `basic lint` already names the same job for listings.

Code198x's first asset course teaches drawing a sprite the Spectrum can show
(code198x/docs `plans/2026-12-01-course-pilot.md`, steps 5 and 7). Each stage
checks the learner's image in the browser. The rules already live here, in
`mediaspec198x` and the converter, so the lint ships from here
(the 198x family's decision *Lesson capabilities ship as family packages* (private)).

## What it reports

Input: a sprite as RGBA pixels, a machine id, and optionally a mode, a palette
interpretation, an expected size, the sprite's paper colour and a mask. Every
pixel must be a colour the machine can show.

Whether a pixel may be see-through is a rule of the machine, agreed with
Steve on 2026-12-03. The Spectrum has none: every pixel of a cell is its ink
or its paper, and whatever shows around a masked sprite takes those two
colours. So on the Spectrum a pixel with alpha below 255 is a finding, every
pixel counts toward its cell's colours, and the mask does the job alpha would.
Machines with real sprite transparency get their own rule when they're added.

A Spectrum mask is the sprite's size, in black and white only, as its bytes
are: black (bit 0) where the sprite clears the background, white (bit 1)
where the background shows through. The sprite's shape is every pixel that
isn't its paper colour (black unless the stage names another), and each shape
pixel needs black under it. Mask beyond the shape is allowed: an outline is a
real technique.

Findings are data, grouped by 8 × 8 cell so a page can highlight cells. A
page writes its own explanation; the CLI prints a short one.

| Rule | Reported when | Data |
|---|---|---|
| `size` | the size isn't whole cells, or isn't the expected size | expected and found width and height, cell size |
| `mask-size` | the mask isn't the sprite's size, so it isn't compared | both sizes |
| `see-through` | a pixel isn't fully opaque, on a machine with no see-through pixels | cell, pixel count |
| `off-palette` | a pixel isn't exactly a palette colour | cell, colour, pixel count, nearest palette colour |
| `cell-colours` | a cell's colours break the mode's rule (Spectrum: more than one ink and one paper, or ink and paper from different BRIGHT halves) | cell, the palette indices found |
| `mask-colours` | a mask pixel is neither black nor white | cell, pixel count |
| `mask-gap` | a shape pixel has white under it, so the background would show through | cell, pixel count |

The lint never changes the image. Findings come out in a fixed order (rule,
then cell row, then cell column), under the determinism contract. Colour
matching is exact, the same as the converter's "already constrained" pre-pass,
with the lowest index winning for Spectrum black (0 and 8 are the same
colour).

Spectrum first. Other machines return an "unsupported" error until their
rules are added; the API already takes the machine by name.

## Steps

### PR 1: the lint and the command

1. **New crate `crates/build198x-image-lint`** (internal, `publish = false`,
   depends only on `mediaspec198x`, so the browser build never pulls in the
   `image` crate). `lint(&Request) -> Result<Vec<Finding>, Error>`, with
   `Error` for an unknown machine, mode or palette, a buffer of the wrong
   length, or an unsupported machine.
   *Verified by* unit tests per rule, each with a passing and a failing case.
2. **The converter uses the same cell rule.** The Spectrum arm of
   `cell_input_already_constrained` in `crates/build198x/src/convert/pipeline.rs`
   calls the lint crate's cell predicate instead of its own copy. Nothing
   else in the converter changes. `build198x` then depends on an unpublished
   crate, so release-plz's packaging is checked before merging.
   *Verified by* the existing converter tests and goldens, unchanged, and a
   new test that an on-palette image with a clashing cell isn't "already
   constrained". No existing test failed when the rule was loosened; the new
   one does.
3. **`build198x image lint <sprite.png>... --machine <id> [--mask <m.png>]
   [--size WxH] [--paper <index>] [--mode <m>] [--palette <p>] [--format text|json]`.** It
   decodes PNGs with the existing decoder and prints
   `path:cell X,Y: rule: message`, or JSON shaped like `basic lint`'s. Exit 1
   on findings, 2 for usage, 3 for an unreadable image. `--paper <index>`
   names the sprite's paper.
   *Verified by* CLI tests on the fixtures below, including each exit code.
4. **Fixtures** in `crates/build198x/tests/fixtures/image-lint/sinclair-zx-spectrum/`:
   a reference sprite and mask, a different correct sprite (with an outlined
   mask), and wrong ones: an attribute clash, mixed BRIGHT halves, a
   see-through pixel, an off-palette colour, a mask with a gap, a mask in
   another colour, and a size that isn't whole cells. The website tests against the
   same files.
   *Verified by* every wrong fixture failing with its expected rule, and both
   correct ones passing.

### PR 2: `@build198x/web`

5. **New crate `crates/build198x-web`** (internal), a `wasm-bindgen` wrapper:
   `lintImage(machine, rgba, width, height, options)` returning the findings
   as a JSON string, the same objects `image lint --format json` prints
   without `path` and `message`. A string keeps `js-sys` and `serde` out. It first shipped as 0.1.0 with
   its own semver in `[package.metadata.npm]`; Steve then chose to have it
   take build198x's release version, so each release republishes it and a
   change to the lint can't miss the browser (the 198x family's decision *Browser bundles ship as npm packages, built once by their producer* (private), amended 2026-12-03).
6. **`scripts/build-npm.sh` and `.github/workflows/publish-npm.yml`**, as
   Asm198x does it: publish from a release tag only, with npm trusted
   publishing and provenance (the 198x family's decision *Browser bundles ship as npm packages, built once by their producer* (private)).
7. **CI builds the package and runs it under Node against the PR 1
   fixtures**, so the CLI and the package give the same findings.
8. **Steve publishes 0.1.0 by hand once and adds the npm trusted-publisher
   entry.** Only he can. Later releases publish themselves.

### Then, in Code198x

The website pins `@build198x/web` exactly, and the sprite course's stages call
it. That work belongs to the course, not this plan.

## Not in scope

Converting, dithering or fixing an image; machines other than the Spectrum;
reading SCR or other machine formats (the course works from PNG art).
