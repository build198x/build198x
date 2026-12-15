# Reduce enlarged art to its own size

**Status: done.** Steve asked for this step on 2026-12-15, after reviewing a guide to making pixel art with AI tools, and approved it with [#163](https://github.com/build198x/build198x/pull/163). The gate is in [`decisions/demand-gate-descale.md`](../../decisions/demand-gate-descale.md).

The sprite course's pixel editor promises import from other editors, but it refuses any PNG that isn't the sprite's exact size. A 400% export is the usual case. This step reduces such art to one pixel per art pixel, in one function that the CLI and `@build198x/web` share.

## What it does

`descale(Pixels, &DescaleOptions) -> Result<Descaled, DescaleError>` in `crates/build198x-image-lint/src/descale.rs`.

| Option | Meaning |
|---|---|
| `Grid::Detect` (default) | the largest scale, the same across and down, at which every block is one colour: the greatest common divisor of every run length along rows and down columns |
| `Grid::Scale { x, y }` | blocks of this size |
| `Grid::Size { width, height }` | the art's size; the image must be a whole multiple |
| `Mixed::Refuse` (default) | a block of more than one colour refuses the image |
| `Mixed::MostCommon` | such a block takes its most common colour; ties go to the first in reading order |

Refusals: `not-whole`, `not-enlarged` (detection found no scale above one) and `mixed` (with the first block and the count). Colours and alpha pass through exactly. A size equal to the image's own is a copy, so an editor can call it on every import.

## Steps

1. **The function and its unit tests** in `build198x-image-lint`, with no new dependencies, so the browser build stays small.
   *Verified by* tests for detection, a separate scale across and down, a known size, a size that doesn't divide, a mixed block refused and resolved, ties, alpha, and bad input.
2. **`build198x image descale <art.png> -o <out.png> [--scale N|XxY | --size WxH] [--mixed refuse|most-common] [--force] [--format text|json]`.** Exit 4 when the image can't be reduced, 5 for an existing output or one that would replace the input, 3 for an unreadable input, 2 for usage.
   *Verified by* `tests/image_descale_cli.rs` on fixtures made from the lint's `reference.png`: an exact 4× enlargement, the same with three stray pixels, and one column too wide.
3. **`descaleImage(rgba, width, height, DescaleOptions)` in `@build198x/web`**, returning the reduced bytes or the refusal as JSON, the same fields the CLI prints.
   *Verified by* the crate's unit tests and `scripts/test-npm.mjs`, which runs the built package on the same fixtures.

## Then, in Code198x

Once a release carries `descaleImage`, the website's `PixelEditor` import calls it with the sprite's size before comparing sizes, and says when it reduced the art. That change belongs to the website.

## Not in scope

See the decision's scope fence: no grid offset, no guessing through noise, no palette snap or alpha threshold, no enlarging.
