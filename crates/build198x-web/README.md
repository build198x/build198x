# @build198x/web

Build198x in the browser. It holds the image lint, which reports where an
image breaks what a retro machine can show, the sprite encoder, which
turns art that passes into the bytes a program draws, and `descaleImage`,
which reduces enlarged art to its own size. It also builds BASIC listings. It's
the same Rust as `build198x image lint`, `image sprite`, `image descale` and
`basic`, compiled to WebAssembly,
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

## Enlarged art

```js
import init, { descaleImage, DescaleOptions } from '@build198x/web';

await init();
const options = new DescaleOptions();
options.setSize(16, 16); // optional: the art's own size
const result = JSON.parse(descaleImage(rgba, 64, 64, options));
options.free();
```

`descaleImage` reduces art that arrives enlarged, such as a 400% export from
an editor, to one pixel per art pixel. The grid starts at the top-left pixel
and every block is the same size. Each block becomes one pixel of its colour,
kept exactly, alpha included, so the lint still sees see-through edges and
colours the machine can't show.

The result has `width`, `height`, `scale` (`[x, y]`), `mixed_blocks` and
`rgba` (an array of bytes). When the image can't be reduced it has
`refused` instead, with its data:

| `refused` | Means | Data |
|---|---|---|
| `not-whole` | the image isn't a whole multiple of the size, or whole blocks of the scale | `width`, `height`, and `size` or `scale` |
| `not-enlarged` | no scale larger than one fits every block | `width`, `height` |
| `mixed` | blocks hold more than one colour, so the image was resampled | `first` (`{ column, row }`), `colours`, `blocks` |

Without `setSize(width, height)` or `setScale(x, y)`, the scale is the
largest, the same across and down, at which every block holds one colour.
Art whose own shapes all line up with a bigger grid reads as bigger blocks, so
an editor that knows the sprite's size should set it. `setMostCommon()` keeps a
mixed block's most common colour, never an average, instead of refusing the
image. `descaleImage` throws for a bad buffer or a zero size or scale.

## BASIC listings

```js
import init, { buildBasic } from '@build198x/web';

await init();
const built = JSON.parse(buildBasic('acorn-bbc-micro', listing, 'train', false));
```

`buildBasic(machine, source, name, autorun)` does what `build198x basic` does.
The machine is `acorn-bbc-micro`, `amstrad-cpc`, `commodore-c64`,
`commodore-vic-20` or `sinclair-zx-spectrum`. The Amstrad CPC's BASIC is version
1.0, the CPC464's, and the VIC-20 has no RAM added.
`name` is the tape's file name, and `autorun` makes a Spectrum tape run once
loaded. A listing the machine's BASIC can store gives:

| Key | Holds |
|---|---|
| `findings` | what the lint says about it, empty when it passes |
| `program` | the bytes the machine's BASIC stores |
| `file` | the bytes the machine loads, as a `.uef`, `.prg` or `.tap` |
| `extension` | which of those it is |
| `lines` | how many numbered lines it has |
| `autorun` | the line it runs from, or `null` |

The command won't build a listing that has findings. A page has a learner's
typing, so it gets both and decides: BASIC doesn't mind a line number that
isn't lined up (`listing-form`) or lines typed out of order (`line-order`).

Each finding has a `line` (0 when it isn't about one line), a `column` (or
`null`), a `rule` and a `message`. The rules are the ones `build198x basic
lint` lists. A line that can't be turned into BASIC is `unreadable`, and then
the result has only `findings`.
`buildBasic` throws for a machine with no BASIC here.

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

The image tools support only the ZX Spectrum so far.

Source: [build198x/build198x](https://github.com/build198x/build198x),
`crates/build198x-web`. Licence: GPL-2.0-or-later.
