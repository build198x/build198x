# Decision: reduce enlarged art to its own size — the sprite course's import opens it

**Status:** Active. Steve asked for the step on 2026-12-15. The command's name, its options and the scope fence below are proposed with the [plan](../docs/plans/2026-12-15-image-descale.md) for his review.

**Date:** 2026-12-15.

## The decision

Build198x gains **`build198x image descale`**, and `@build198x/web` gains **`descaleImage`**. Both reduce enlarged pixel art, such as a 400% export from an editor, to one pixel per art pixel. They share one function in `build198x-image-lint`, beside the lint and the sprite encoder, so the command line and a lesson page reduce art the same way.

- **The grid is whole blocks from the top-left pixel.** Every block is the same size. The scale comes from the art's known size, from a given scale, or, when neither is given, from the pixels: the largest scale, the same across and down, at which every block holds one colour.
- **Colours are kept exactly, alpha included.** A block becomes one pixel of its colour. Nothing is averaged, snapped to a palette or made opaque, so the lint still reports colours the machine can't show and see-through edges.
- **A block of more than one colour is refused by default.** It means the image was resampled. On request, the block keeps its most common colour instead, never an average, with ties going to the colour found first.

It passes the membership test: it *converts build inputs into machine-ready data*, as the step before the lint and the encoder.

## The concrete need (the gate)

Per [`demand-gate-opening.md`](demand-gate-opening.md), each tool starts when its own concrete need fires. The need is the Code198x **sprite course** ([brief](https://github.com/code198x/docs/blob/main/platforms/sinclair-zx-spectrum/courses/sprites/brief.md)), whose pixel editor promises "PNG export and import, so a learner can move to Aseprite or another tool and bring the art back to be checked".

- **The editor refuses any PNG that isn't the sprite's exact size.** A 16 × 16 sprite exported at 400% comes back as 64 × 64 and is turned away with "Nothing was changed".
- **Editors commonly export enlarged.** Aseprite's export has a resize option, and art shared online is usually enlarged so the pixels can be seen.
- **The check must match the command line.** Under the 198x family's decision *Lesson capabilities ship as family packages* (private), every rule, check and conversion a lesson page uses lives in `@build198x/web`, so the editor can't carry its own copy.

The method follows the clean-up that open-source tools apply to generated pixel art: measure the grid, take each cell's most common colour, never the average. Only the part that serves the need is taken.

## Why not a converter option

`build198x image` resamples photographs to a screen with an area-average filter. That's right for a photograph and wrong for pixel art, but changing it would change every golden the converter is held to. `descale` is a separate step that a pipeline runs first, and it keeps the converter's output the same.

## Scope fence

- **No grid offset.** The grid starts at the top-left pixel. A screenshot crop that cuts a block in half is refused as not whole.
- **No guessing a grid through noise.** Detection needs every block to be one colour. For resampled art, give the size or the scale, and ask for the most common colour.
- **No palette snap and no alpha threshold.** The lint reports both, and stage 3 of the sprite course teaches fixing them.
- **No enlarging.** Showing art at a whole-number scale is the viewer's job.

## Drift triggers

- **"Average the block"** — no. An average makes colours the art never had.
- **"Snap to the palette while descaling"** — that hides the lint's `off-palette` finding and does the learner's exercise for them.
- **"Detect a fractional scale"** — a fractional enlargement isn't whole blocks. Refuse it.
