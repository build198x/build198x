# Decision: keep an indexed PNG's palette in its own order

**Status:** Active. Approved by Steve on 2026-12-15.

**Date:** 2026-12-15.

## The decision

`build198x image` gains **`--keep-palette`** for `commodore-amiga-ocs`, with `--format planar` or `ilbm` at `--size native`:

- **The palette comes from the input.** It must be an indexed PNG (colour type 3). Its PLTE entries become the colour registers in the order the PNG gives, including entries the art doesn't use.
- **Each pixel keeps its index.** There is no quantising, no dithering and no resampling. A pixel whose colour isn't in the palette is an error, not a nearest match.
- **The palette must be one the machine can show.** Every entry must sit on the 12-bit gamut, the entries must be different colours, and there can't be more of them than the mode's planes can index.
- **The report says so.** Its palette section's `kind` is `kept`, and `options` carries `"keep_palette": true`.

Without the flag nothing changes: the converter generates a palette and sorts it by red, green, blue.

It passes the membership test: it *converts build inputs into machine-ready data*, and it changes only where the colours go.

## The concrete need (the gate)

Per [`demand-gate-opening.md`](demand-gate-opening.md), each tool starts when its own concrete need fires. The need is the West Midlands Amiga Group demo that opened [`demand-gate-amiga-planar.md`](demand-gate-amiga-planar.md), now repainting its art by hand as finished indexed pictures.

- **Its program writes colour registers by number.** The copper loads each band's colours at the band's top, swaps a second set of colours into the town's band on the street's first line, and will flicker the windows by rewriting their registers. All of that needs each colour at a known index.
- **The sorted order moves colours when the art changes.** Sorting by value means a new colour anywhere in a picture can shift every colour after it. The demo's build already checks the tree's palette against a fixed string of hex for this reason.
- **A palette swap needs a colour at the same index in both palettes.** The town's street row is one colour, the same in both of its palettes, so the swap partway along the line can't show. Sorting can't promise that.

Pixel-art editors such as Aseprite, Pro Motion and Grafx2 save indexed PNGs with the palette in the artist's order, so the art file can carry the order itself.

## Scope fence

- **Indexed PNG only.** A truecolour PNG has no order to keep. No separate palette file or list of colours on the command line.
- **Amiga planar and ILBM at native size only.** Spectrum and C64 palettes are fixed, and fitting art to the screen resamples it.
- **No partial keeping.** Either the whole palette is the input's, or the converter makes one.
- **Transparency is not read.** PLTE gives colours only. Colour 0 is see-through on the Amiga whatever its colour.

## Drift triggers

- **"Map the pixels to the nearest kept colour"**: no. A pixel off the palette is an error, so a slip in the art shows at once.
- **"Drop the unused entries"**: no. They hold registers the program relies on.
- **"Make kept order the default for indexed PNGs"**: that changes the output of every existing indexed input. The flag stays opt-in.
