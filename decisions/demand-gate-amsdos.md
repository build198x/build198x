# Master an Amstrad CPC disc that `RUN"DISC` starts

**Status:** Active.

**Decided:** 2026-12-23.

`build198x amsdos` makes an AMSDOS disc whose program starts when the player
types `RUN"DISC`. The owner asked for it to complete the Amstrad CPC's media,
after its tapes. No game needed it yet, so other machines still wait for a
consumer or the same request.

## What it makes

- **From `--code`:** a machine-code program, with or without a loading screen.
  The options mean what they do for a CPC tape.
- **From `--basic`:** a listing, linted and stored as `build198x basic` does it,
  tokenised or as plain text.
- One side of 40 tracks in the CPC's data format, as a `.dsk` image.

`format198x-amstrad-cpc-dsk` owns the disc's layout. This tool decides what goes
on it.

## Choices

- **The player types a command.** The CPC has no key that starts a disc, as SHIFT
  and BREAK do on a BBC Micro. The other way in is `|CPM`, which runs a boot
  sector. That is no less typing, and would mean writing our own loader.
- **The name is `DISC` unless `--name` says otherwise**, so the command is the
  same for every disc.
- **The loading screen uses the tape's generated loader.** AMSDOS adds `.BIN` to
  a name with no extension, so `LOAD "!SCREEN"` works from either.
- **A program must end by `&A6FF`.** A program filling &0040 to &A6FF loaded with
  every byte correct on a CPC664 and a CPC6128, in Emu198x and MAME, with and
  without a loading screen. One that ran to &A70F never started, because AMSDOS
  keeps its data there.
- **BASIC 1.0 is the default**, as it is for tapes, because a CPC464 with a disc
  drive runs it and so do the later models.

## Out of scope

The system and IBM formats, 80 tracks, two sides, extra files, adding to an
existing disc, protected files, CP/M programs, and copy protection.
