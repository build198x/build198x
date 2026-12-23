# Master a BBC Micro disc that starts its program

**Status:** Active.

**Decided:** 2026-12-23.

`build198x dfs` makes an Acorn DFS disc whose program starts when SHIFT and
BREAK are pressed. The owner asked for it to complete the BBC Micro's media,
after its tapes. No game needed it yet, so other machines still wait for a
consumer or the same request.

## What it makes

- **From `--code`:** a machine-code program, with or without a loading screen.
  The options mean what they do for a BBC Micro tape.
- **From `--basic`:** a listing, linted and tokenised as `build198x basic` does.
- One side of 40 or 80 tracks, as an `.ssd` image.

`format198x-acorn-dfs` owns the disc's layout. This tool decides what goes on it.

## Choices

- **`!BOOT` is text, run with `*OPT 4,3`.** It holds the one command a player
  would type. That treats BASIC and machine code alike, and a machine-code
  program can return to BASIC with `RTS`.
- **The loading screen uses the tape's generated loader**, so the two media
  behave the same.
- **A program loads at `&1900` or above.** The DFS uses the memory below, and
  *The Advanced Disk User Guide for the BBC Microcomputer* (section 23.3) gives
  `&1900` as `PAGE` with a disc. A program written for tape at `&0E00` has to be
  assembled again, or move itself down.

## Out of scope

Two-sided discs, extra files, adding to an existing disc, ADFS, copy protection,
and a program that moves itself below `&1900`.
