# Decision: Master System tiles — Full House opens the second tile machine

**Status:** Active. Approved by Steve on 2026-12-27.

**Date:** 2026-12-27.

## The decision

`build198x tiles` takes `--machine sega-master-system`. It converts PNG screens, fonts, blocks and sprites into Mode 4 tiles, screen maps and colour RAM, using the converter that the [NES opened](demand-gate-nes-tiles.md).

## The concrete need (the gate)

The brief for [Full House](https://github.com/code198x/docs/blob/main/platforms/sega-master-system/games/full-house/brief.md), the first Master System game on Code198x, says the course needs "a Master System tile converter in Build198x, with flips, two palettes and duplicate tiles removed". The prototype converts its art with its own script, which learners can't use for theirs.

## What the machine added

- **Tiles in front of sprites.** The map entry has a flag for this, and the game's idea depends on it. A mask PNG sets it, because a picture can't show it.
- **Recolouring.** The game draws its scenery in one palette and shows it in a darker one, which has fewer different colours. Matching the dark colours would lose detail that the light needs back. So the art is drawn in the full palette, and a mask names the palette to show.
- **One set of tiles.** Backgrounds and sprites share 448, and a sprite can only number 256 of them. The converter places both and refuses art that can't fit.
- **`equ` symbols.** Asm198x's PasmoNext syntax doesn't accept `NAME = value`.

## Colours

Sega's *Software Reference Manual for the Sega Mark III* (1986) gives each gun four levels: off, 1/3, 2/3 and full. The converter uses those as 0, 85, 170 and 255. Emu198x shows slightly different values for each version of the video chip, so its screenshots can't be converted back directly.

## Evidence

Full House's own art went through the command on 2026-12-27. Every tile of both screens and the audience matched the prototype's data in its pixels and its in-front flag. All-black tiles, the same in both palettes, were the only ones to name a different palette. Emu198x showed identical pictures from both sets of data, on a Master System with each version of the video chip. Nothing has been tried on a real console.

## Scope fence

- **Mode 4 at 192 lines.** The older TMS9918 modes and the taller screens are out.
- **Screen-sized maps.** Scrolling scenery wider or taller than the screen waits for a game that needs it.
- **No Game Gear yet.** Its colours have four bits a gun, so it needs its own profile.
- **No cartridge header.** `build198x crt` writes that: see [`demand-gate-crt.md`](demand-gate-crt.md).
- **A tile that fits both palettes uses `bg0`.**

The other limits in the NES record apply here too: declared palettes, no quantising, and refusing rather than dropping.
