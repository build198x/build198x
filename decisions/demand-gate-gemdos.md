# Master an Atari ST disk that starts by itself

**Status:** Active.

**Decided:** 2026-12-28.

`build198x gemdos` makes a disk that an Atari ST starts when it is turned on. The
owner asked for it once Asm198x could write standard ST programs. Until now, the
family's one ST game wrote its disk with its own script.

## What it makes

- **From `--program`:** a TOS program, in the disk's `AUTO` folder.
- **From `--screen`:** a second program that shows a DEGAS or NEOchrome picture. It
  comes first in the folder, so the picture stays up while the other one loads.
- One side of 80 tracks as a `.st` image, or two with `--sides 2`.

[`format198x-fat12`](https://crates.io/crates/format198x-fat12) owns the disk's
layout. This tool decides what goes on it, and fills in the boot sector.

## Choices

- **`AUTO` starts it, not a boot sector.** TOS loads the program at a free address
  and fixes it up, so nothing depends on the TOS version or the memory fitted. A
  game for one fixed address can be wrapped in a program that copies it there: the
  family's *Wet Cement* prototype was tried that way and ran.
- **It takes a finished program, not raw code.** Asm198x writes the header and the
  list of addresses to fix up. Both are checked here, so a damaged file is refused
  instead of crashing the machine.
- **The boot sector holds no code**, and is changed if its words happen to add up to
  the value that marks one to run.
- **The serial number comes from the contents.** TOS uses it to notice a changed
  disk, and the same input must still give the same bytes.
- **One side is the default**, because some ST drives are single-sided.
- **A monochrome monitor skips the picture**, which it couldn't show.

## Checked

With Atari's own TOS, and nothing typed.

- **MAME, TOS 1.00, 1.02 and 1.04:** a low resolution picture showed and the program
  started. All 32,000 bytes and 16 colours were right, as was every address checked
  in the program. A medium resolution picture on a two-sided disk did the same on
  1.04.
- **Emu198x, TOS 1.00 on a 520ST and 1.04 on a 1040ST:** the same low resolution
  picture, checked by eye.
- **A monochrome monitor, in both emulators:** the picture was skipped and the
  program started.
- ***Wet Cement*:** ran from `AUTO` in both emulators.

None has been run on a real ST.

## Out of scope

Extra files, adding to an existing disk, boot sector programs, GEM programs that
start from the desktop, `.msa` images, high-density disks and copy protection.
