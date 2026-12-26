# Master an MSX disk that starts by itself

**Status:** Active.

**Decided:** 2026-12-26 (build198x/build198x#236).

`build198x msxdos` makes a disk that an MSX with a disk drive starts when it is
turned on. The owner asked for it to complete the MSX's media, after its tapes.

## What it makes

- **From `--code`:** a machine-code program, with or without a SCREEN 2 loading
  screen. The options mean what they do for an MSX tape.
- **From `--basic`:** a listing, linted and stored as `build198x basic` does it,
  tokenised or as plain text.
- One side of 80 tracks as a `.dsk` image, or two with `--sides 2`.

[`format198x-fat12`](https://crates.io/crates/format198x-fat12) owns the disk's
layout. This tool decides what goes on it, and supplies the boot sector's code.

## Choices

- **BASIC starts it.** An MSX runs `AUTOEXEC.BAS` when it starts, so that is the
  listing, or a short loader for the program. A boot sector of our own could load
  a program too, but would need its own disk code.
- **The boot sector does nothing.** The disk ROM calls it twice, and it returns
  both times. The ROM then looks for MSX-DOS, doesn't find it, and starts BASIC.
- **One side is the default.** Some MSX drives, such as the Panasonic CF-3300's,
  are single-sided and can't read a two-sided disk. 360 KB is far more than one
  program and a picture need.
- **The picture is one ordinary `.sc2` file.** With a disk system, BASIC loads
  one straight into video memory. The tool puts every sprite off the screen.
- **A program must end by `$DAFF`.** BASIC's stack reached down to `$DB05` while a
  CF-3300 loaded a disk.

## Checked

In MAME, with the machines' own ROMs. A program filling `$8000` to `$DAFF` and
its picture arrived with every byte correct, with nothing typed: from one side on
a CF-3300 (an MSX1) and a Philips VG-8235, and from two on a Sony HB-F700P and a
Philips NMS 8255. MAME gives no access to the CF-3300's video memory, so its
picture was checked by eye. A 3,000-byte program started at its own entry address
on the CF-3300 and a Sony HB-F500P. A stored listing ran on the CF-3300, and a
plain-text one on an NMS 8245.

Emu198x can't load MSX disks yet, and none has been run on a real MSX.

## Out of scope

5.25-inch formats, extra files, adding to an existing disk, MSX-DOS programs,
folders, MSX2 screens and copy protection.
