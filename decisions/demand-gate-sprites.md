# Decision: a sprite encoder, Spectrum first — the sprite course opens the sprite lane

**Status:** Active. Approved by Steve on 2026-12-03 with the Code198x [sprite course build plan](https://github.com/code198x/docs/blob/main/plans/2026-12-03-sprite-course.md).

**Date:** 2026-12-03.

## The decision

Build198x's next tool is a **sprite encoder**, `build198x image sprite`, with the **ZX Spectrum as its first machine**. It turns lint-clean sprite art, and a sheet of frames, into the bytes a program draws.

- **Machine profiles drive it.** Each machine's sprite profile in `mediaspec198x` states the allowed sizes, how pixels become bytes, where colours come from, how the background shows through, and the byte layout. The encoder reads the profile; nothing Spectrum-specific lives in its core.
- **One encoder, two front ends.** The encoder lives in `build198x-image-lint`, beside the rules it depends on. The CLI and `@build198x/web` both call it, so a lesson page and the command line produce the same bytes.
- **Output, for the Spectrum:** three blocks per frame, each a binary file an assembler includes with `INCBIN`. The bitmap and mask are rows top to bottom, bytes left to right; the attributes are one byte per 8×8 cell.
- **It refuses art the machine can't show,** with the lint's findings, and never encodes it.

It passes the membership test: it *converts build inputs into machine-ready data*.

## The concrete need (the gate)

Per [`demand-gate-opening.md`](demand-gate-opening.md), each tool starts when its own concrete need fires. The need is the Code198x **sprite course**, step 7 of the course pilot ([brief](https://github.com/code198x/docs/blob/main/platforms/sinclair-zx-spectrum/courses/sprites/brief.md)).

- **Its last stage runs a learner's sprite on the page's Spectrum.** The page needs the bytes, from the same code the command line uses.
- **Sprites are taught by one pattern on every machine** ([course specification](https://github.com/code198x/docs/blob/main/specifications/course.md#courses-shared-across-machines)). Each machine's sprite course needs the same encoder with its own profile.
- **`build198x image` writes only whole screens,** such as `.scr`, Koala and IFF ILBM, so nothing converts a sprite today.

## Why not `tiles`

[`build198x tiles`](demand-gate-nes-tiles.md) converts art for machines whose display is built from tiles, into a shared pattern table with a budget. A Spectrum sprite is drawn into a bitmap screen, with no table and no budget. The two tools share profile axes in `mediaspec198x` instead: pixel encoding, colour source and see-through model are each defined once. When a tile machine's sprite course arrives, its sprite profile can draw on its tile profile.

## Scope fence

- **One machine ships: the Spectrum.** Other machines join with a profile, when their sprite course is designed.
- **No pre-shifting.** Copies of a sprite at each pixel offset are drawing-code choices. Games make them.
- **No interleaved mask-and-data pairs** until a game needs them. They'd be a layout option, not the default.
- **No timing data.** A sheet carries frames only. Animation timing belongs to the program that plays it.

## Drift triggers

- **"Special-case the Spectrum in the encoder"** — no. Put it in the profile, or extend the model with a new axis.
- **"Emit `DEFB` source instead of binaries"** — outputs are memory images an assembler includes with `INCBIN`.
- **"Encode art with findings and warn"** — refuse and report, as the lint does.
