# Master a C64 disk that `LOAD"*",8` and `RUN` start

**Status:** Active.

**Decided:** 2026-12-23.

`build198x d64` makes a 1541 disk whose program starts when the player types
`LOAD"*",8` and `RUN`. The owner asked for it to complete the C64's media, which
also need a tape and a cartridge. No game needed it yet, so other machines still
wait for a consumer or the same request.

## What it makes

- **From `--code`:** a machine-code program. A `.prg` gives its own load
  address, because that is what C64 assemblers write.
- **From `--basic`:** a listing, linted and stored as `build198x basic` does it.
- Either can have a loading screen, from the Koala Painter and Art Studio files
  `build198x image` makes.

`format198x-commodore-c64-d64` owns the disk's layout. This tool decides what
goes on it.

## Choices

- **The player types two commands.** A program can start itself by loading over
  the KERNAL's vectors, but only if the player adds `,1` to the `LOAD`, so it
  saves little and fails when they forget.
- **A program that `RUN` can start is stored as it is.** Anything else gets a
  loader in machine code. A BASIC loader would sit at `$0801`, where most C64
  programs load.
- **The loader finishes from `$02A7`**, 89 bytes the C64 leaves free, so the
  program can load over the rest of it.
- **The picture sits beneath the KERNAL at `$E000`, with its colours at
  `$CC00`.** That leaves `$0801` to `$CBFF` for the program.
- **The screen goes back to normal before the program starts**, so a program
  finds the same machine with or without a loading screen.
- **An entry beneath the BASIC ROM is refused**, because the ROM would run
  instead. A program can still load there, and switch the ROM out itself.

Programs filling `$0801` to `$CBFF` with a picture, and `$0801` to `$CFFF`
without, loaded with every byte correct in Emu198x and MAME.

## The VIC-20 (2026-12-24)

`--machine commodore-vic-20` makes the same disk with a loader for that machine.
[The tape's record](demand-gate-tape-master.md) covers the choices and what has
been run.

## Out of scope

Fast loaders, sprites and music while loading, extra files, 40 tracks, 1571 and
1581 disks, programs above `$CFFF`, adding to an existing disk, and copy
protection.
