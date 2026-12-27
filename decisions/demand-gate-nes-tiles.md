# Decision: a tile converter, NES first — Dash's rebuild opens the tilemap lane

**Status:** Active. Approved by Steve on 2026-12-01 with the [plan](../docs/plans/2026-12-01-nes-tiles.md).

**Date:** 2026-12-01.

## The decision

Build198x's next tool is a **tile converter**, `build198x tiles`, with the **NES as its first machine**. Its core is generic: tile shape, pixel encoding, palettes, palette regions, map entries, flips and sprite rules come from machine profiles in `mediaspec198x`. Other tile machines join by adding a profile.

- **Input:** PNG art, either whole screens, sets of 16×16 blocks, sprite sheets or fonts, plus a file that declares the palettes as NES colour numbers.
- **Output, for the NES:** one shared pattern table (`.chr`), nametables with attribute tables (`.nam`), the palette RAM image (`.pal`), block tables, an assembler include of tile and block numbers, and a JSON report.

It refuses any input that breaks the hardware's limits, and says why.

It passes the membership test: it *converts build inputs into machine-ready data*. It isn't assembly, emulation, cataloguing or playback.

## The concrete need (the gate)

Per [`demand-gate-opening.md`](demand-gate-opening.md), each tool starts when its own concrete need fires, and the opening record names sprite, charset and tilemap converters as gated until then. The need: the **Dash rebuild** for the Code198x NES course ([plan](https://github.com/code198x/docs/blob/main/plans/2026-12-01-dash-rebuild.md), decision 7; [brief](https://github.com/code198x/docs/blob/main/platforms/nintendo-entertainment-system/games/dash/brief.md)).

- **The current tool is a throwaway generator.** The art board was built with a scratch generator that paints colour indices in code. It can't take artwork drawn in an editor, and it's not something learners can use.
- **The lessons need reproducible data.** They supply the art as PNG sources plus converted data, so the data must be reproducible from the PNGs.
- **Learners need a tool.** They're invited to draw their own art and convert it, so the converter is a tool learners use, not only an internal one.

Issue: [build198x/build198x#136](https://github.com/build198x/build198x/issues/136).

## Why a new command, not another `image` format

`image` converts each picture on its own into a bitmap screen format: a Spectrum `.scr`, a Koala file, an ILBM. An NES pattern table is shared: Dash's game screen, title screen, font, blocks and every animation frame must all fit in one 256-tile table, and their tiles merge. That's a project-level operation over several inputs, with a shared budget. Running it as a batch of independent `image` conversions would hide the budget that matters most. `tiles` is named for the operation, not the machine. Other tile machines, such as the Game Boy, the Master System or C64 character sets, can join it when their own demand fires.

## Scope fence

- **Declared palettes only.** The artist states the four background and four sprite palettes as NES colour numbers. Each pixel must match a colour in one of them under the pinned RGB interpretation. That removes the ambiguity of NES colours with identical RGB values: `$20` and `$30`, and the several blacks.
- **No quantising and no dithering.** Art is drawn to fit. Converting a photograph into NES limits is a separate tool, behind its own gate.
- **No inferred palettes.** Working palettes out from the art can come later, behind its own gate.
- **No stage maps yet.** Converting a stage from a PNG is real demand from the Dash plan's final unit, but its data format is fixed by Dash's step 4. It follows as its own slice.
- **NROM-shaped output** for the NES: one 8 KB pattern table. Bank switching belongs to a later game's gate.
- **Each machine opens on its own demand.** The Master System followed the NES: see [`demand-gate-master-system-tiles.md`](demand-gate-master-system-tiles.md). `--machine` refuses every other tile machine.

## Drift triggers

- **"Guess the colour number from RGB"** — no. Palettes are declared, because the RGB interpretation can't tell `$20` from `$30`.
- **"Emit `.byte` source instead of binaries"** — outputs are native memory images that Asm198x includes with `.incbin`. The include file carries only symbol values.
- **"Add an NES special case to the core"** — no. Put it in the profile, or extend the model with a new axis.
- **"Quietly drop tiles or colours to fit the budget"** — refuse and report. Learners must see why their art doesn't fit.
