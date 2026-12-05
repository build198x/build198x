# Decision: raw Amiga planar output, and art at its own size

**Status:** Active. Approved by Steve on 2026-12-05.

**Date:** 2026-12-05.

## The decision

`build198x image` gains two things for `commodore-amiga-ocs`:

- **`--format planar`** writes the bitplanes as a memory image a program
  includes with `INCBIN`, the way bitplane DMA and the blitter read them, plus
  a palette file of `$0RGB` words for the colour registers.
  - `--layout planes` (the default) stores each whole plane in turn;
    `--layout interleaved` stores one row of every plane in turn.
  - `<name>.pal.bin` holds one big-endian word per colour register from
    COLOR00, padded with `$0000` to `2^planes` entries.
- **`--size native`** keeps the art at its own size instead of fitting it to
  the screen. It applies to `ilbm` and `planar`. `--size screen` stays the
  default, so existing output is unchanged.

The planes come from the ILBM codec in `format198x-commodore-amiga-ilbm`
(encode uncompressed, then `decode_planar`), so the bit layout has one
implementation.

It passes the membership test: it *converts build inputs into machine-ready
data*. Like `image sprite`, its output is a memory image, not a new container.

## The concrete need (the gate)

Per [`demand-gate-opening.md`](demand-gate-opening.md), each tool starts when
its own concrete need fires. The need is an Amiga intro written in 68000
assembly for the West Midlands Amiga Group on 2026-12-05, built with Asm198x
and Build198x.

- **Its scroller font and logo are bitmaps the program blits.** It needs them
  as raw planes, and ILBM wraps the planes in IFF chunks, usually compressed.
- **The art isn't screen-sized.** A font is a strip or grid of 8×8 glyphs and a
  logo is a band across the screen. Fitting either to 320×256 resamples it,
  which blurs pixel art.
- **`image sprite` has no Amiga profile.** Amiga hardware sprites are a
  different shape of data (control words, two planes, 16 pixels wide) from
  blitted bitmaps, and stay a matter for the sprite lane.

## Scope fence

- **Amiga OCS only.** Spectrum and C64 formats are whole screens by
  definition; `--size` and `--layout` are usage errors there.
- **No glyph cutting.** Cutting a sheet into glyphs stored one after another
  waits for a program that needs it, as `--frame` did for sprites.
- **No masks or cookie-cut planes.** A blitter mask is a drawing-code choice;
  a game can make it from the planes.
- **No hardware sprites.** Those belong to `image sprite` when the Amiga
  sprite course arrives.

## Drift triggers

- **"Emit `dc.w` source instead of binaries"**: outputs are memory images an
  assembler includes with `INCBIN`.
- **"Write the bit-packing again for planar"**: take the planes from the ILBM
  codec.
- **"Make native size the default"**: that changes existing output; screen
  stays the default.
