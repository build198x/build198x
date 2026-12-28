# Decision: the ADF master — Amiga assembly's bootable-disk packaging books the media-mastering lane

**Status:** Active. Built 2026-07-10. The library lives in Format198x as
[`format198x-commodore-amiga-adf`](https://github.com/format198x/format198x);
`build198x adf` and the standalone `build198x-adf` binary both consume it from
crates.io.

**Date:** 2026-07-06. Built 2026-07-10.

## The decision

Build198x masters the Amiga bootable `.adf`: a Kickstart-1.x hunk executable plus
a boot block and an authored `startup-sequence` in, a bootable OFS disk image out
— the shape a bare A500/KS1.3 boots straight into the game. This is the mastering
half of the Amiga-assembly build; Asm198x owns the other half.

Two halves, one seam:

1. **Assemble** (`.asm` → KS1.x hunk-exe) → **Asm198x** (`--dialect vasm --exe`).
2. **Master** (hunk-exe + boot block + `startup-sequence` → bootable `.adf`) →
   **Build198x** (this record).

## Why the seam falls here

By the resolved framing/mastering rule
(the 198x family's decision *Tape framing vs tape mastering: the seam runs through the tape, not around it* (private)):
a container whose content is the assembled program *and nothing else* is an
Asm198x framing; the moment a second artifact joins, it is mastering. A bootable
ADF is never just the program — it carries a boot block and an authored
`startup-sequence` that launches it, on an OFS filesystem. Program + loader +
filesystem = mastering, the same shape as Gloaming's loader+SCREEN$+CODE tape
([`demand-gate-tape-master.md`](demand-gate-tape-master.md)). It passes the
membership test: it converts build inputs into a machine-ready medium; it is not
assembly, not emulation, not playback.

## The gate

The Amiga-assembly capture pipeline mastered ADFs with `xdftool` inside the
`commodore-amiga` Docker image, the last build-image holdout of
the 198x family's decision *Code198x's dev workflow migrates onto Emu198x + Asm198x* (private).
A family-owned ADF master is what let that image retire, so the need was present
rather than speculative.

## The ingest contract

Raw hunk-exe + volume name + the `startup-sequence` template, with no dependency
on how the exe was produced — the same raw-binary-in shape as the tape master.
This is the part that binds Build198x: the pipeline must not grow a dependency on
Asm198x's output format beyond "a hunk executable".

## The loading screen

**Decided:** 2026-12-28.

`--screen` takes an IFF ILBM and puts a small program before the main one in the
`startup-sequence`. It shows the picture and ends, and the picture stays up while
AmigaDOS loads the main program. The owner asked for it because the Spectrum, C64
and ST masters already had one.

- **It opens an Intuition screen**, not a display of its own, so AmigaDOS and its
  error messages keep working. Nothing closes the screen. A program that prints to
  the CLI and shows no display of its own would be hidden behind it.
- **It hides the mouse pointer** until another window becomes active.
- **It takes what an Amiga without AGA can show:** 320 or 640 pixels wide, up to 256
  lines or 512 interlaced, including HAM and Extra Half-Brite.
- **It keeps chip memory while the program runs:** 50 KB for 320x256 in 32 colours,
  160 KB for the largest picture. A program that needs nearly all of a 512K Amiga
  should do without one, or use fewer colours.
- **Only `build198x adf` has it.** The standalone `build198x-adf` stays free of picture
  formats.

**Checked in MAME:** Kickstart 1.2, 1.3 and 2.04 on an A500, and 3.1 on an A1200. Every
pixel of a 320x256 picture matched the converter's preview on all four, as did a 640x256
one on 1.3. HAM, Extra Half-Brite, interlaced and NTSC pictures were checked by eye. In
Emu198x, one picture each on 1.3 and 3.1 was checked by eye. None has been run on a real
Amiga.

## The library's own design

How the disk is written — the OFS block structures, determinism, protection bits,
panic-free reads, and why the crate is from-scratch rather than wrapping an
existing one — belongs to the crate, and lives with it in
[`format198x/format198x/decisions/commodore-amiga-adf.md`](https://github.com/format198x/format198x/blob/main/decisions/commodore-amiga-adf.md).

D64, DSK, TRD, MDR and other machines' disk formats each fire their own gate when
a real need appears.
