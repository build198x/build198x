# @build198x/web

Build198x in the browser. It holds the image lint, which reports where an
image breaks what a retro machine can show, and the sprite encoder, which
turns art that passes into the bytes a program draws. It's the same Rust as
`build198x image lint` and `build198x image sprite`, compiled to WebAssembly,
so the page and the command line can't disagree. Code198x's sprite course
checks and converts learners' art with it.

```js
import init, { lintImage, LintOptions } from '@build198x/web';

await init();
const options = new LintOptions();
options.setMask(maskRgba, 16, 16); // optional
const findings = JSON.parse(lintImage('sinclair-zx-spectrum', rgba, 16, 16, options));
options.free();
```

`rgba` is four bytes a pixel, row by row, as a canvas's `getImageData` gives
it. `findings` is an array, empty when the image passes. Each finding has a
`rule`, a `cell` (`{ column, row }`, or `null`) and the rule's own data:

| `rule` | Data |
|---|---|
| `size` | `width`, `height`, `expected` (`[w, h]` or `null`), `cell_width`, `cell_height` |
| `mask-size` | `width`, `height`, `mask_width`, `mask_height` |
| `see-through` | `pixels` |
| `off-palette` | `colour` (`#rrggbb`), `pixels`, `nearest` (palette index) |
| `cell-colours` | `colours` (palette indices) |
| `mask-colours` | `pixels` |
| `mask-gap` | `pixels` |

`LintOptions` also has `setSize(width, height)`, `setPaper(index)`,
`setMode(name)` and `setPalette(name)`. `lintImage` throws for an unknown
machine, mode, palette or paper, a machine the lint doesn't support yet, or a
buffer that isn't `width × height × 4` bytes.

## Sprites

```js
import init, { encodeSprite, spriteProfile, SpriteOptions } from '@build198x/web';

await init();
const profile = JSON.parse(spriteProfile('sinclair-zx-spectrum'));
const options = new SpriteOptions();
options.setMask(maskRgba, 16, 16); // optional
options.setFrame(16, 16);          // optional: cut a sheet into frames
const sprite = JSON.parse(encodeSprite('sinclair-zx-spectrum', rgba, 32, 16, options));
options.free();
```

`encodeSprite` returns `{ findings }` when the art breaks the machine's
limits, with findings as `lintImage` gives them. When the art passes,
`findings` is empty and the result adds `frame_width`, `frame_height` and
`frames`. Frames are read across the sheet, then down. Each frame has
`bitmap`, `mask` (`null` without one) and `attributes`, as arrays of bytes. For
the Spectrum:

- `bitmap`: rows top to bottom, bytes left to right, leftmost pixel in bit 7,
  1 for ink;
- `mask`: the same order, 0 where the sprite covers the background and 1
  where it shows;
- `attributes`: one `FBPPPIII` byte per 8 × 8 cell, left to right then down.

`SpriteOptions` also has `setPaper(index)`, `setProfile(name)` and
`setPalette(name)`. `encodeSprite` throws for an unknown machine, profile,
palette or paper, frames that don't fit the sheet, or a bad buffer.

`spriteProfile(machine, name?)` describes what an editor needs: `width_step`
and `height_step`, `pixels` (`{ encoding, bits_per_pixel }`), `colour`,
`show_through`, `layout`, the mode's `cell` and `pixel_aspect`, the
`palette` (`name` and `colours` as `#rrggbb`, by colour number), whether
pixels may be `see_through`, and the `mask` colours that `covers` and
`shows`.

## The Spectrum's rules

- Every 8 × 8 cell holds one ink and one paper, both from the same BRIGHT
  half. Black goes with either.
- There are no see-through pixels: every pixel is its cell's ink or paper. A
  pixel that isn't fully opaque is a `see-through` finding; a sprite's mask
  does that job.
- A mask is black where the sprite covers the background and white where the
  background shows through, as its bytes are. The sprite's shape is every
  pixel that isn't its paper (black unless `setPaper` says otherwise), and
  each needs black under it. Mask beyond the shape, such as an outline, is
  allowed.

Only the ZX Spectrum is supported so far.

Source: [build198x/build198x](https://github.com/build198x/build198x),
`crates/build198x-web`. Licence: GPL-2.0-or-later.
