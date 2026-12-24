# Master an authored loader and CODE onto a standard +3 disk

Accepted 2026-10-14 for the cross-stack Spectrum qualification consumer
(private 198x issue #84, "Cover native media, snapshots and save-state formats by valid execution route"). This opens the
disk scope deferred by `demand-gate-basic.md`; it does not expand that command.

`build198x plus3` takes an authored BASIC listing and raw assembled CODE with an
explicit decimal load address. It writes a standard 180 KiB +3DOS filesystem in
a CPCEMU DSK: `DISK` autoruns its first stored BASIC line and `DIAG.BIN` carries
the CODE. The loader must name and call that CODE; the tool does not rewrite
the user's BASIC or infer an entry address from raw bytes.

Reuse the current BASIC lint/tokeniser and the newly graduated
`format198x-amstrad-cpc-dsk` library. The user approved this family-owned
dependency; no third-party dependency is added. Byte layouts stay in Format198x
under `module-and-crate-naming.md`.

The CLI supports text/JSON success reports and atomic output. It refuses an
existing destination without `--force`, refuses input aliases, and leaves
existing output intact on invalid input. Deterministic native bytes contain no
host metadata. Qualification must check them independently and load them via
the real +3 ROM and FDC in Emu and MAME.

## The generated loader (2026-12-24)

The owner asked for the Spectrum's media to be completed, so the tool now writes
the loader when `--basic` is left out, as `tape` does, and can add a loading
screen. An authored loader still gives the same disk as before, byte for byte.

- **The program's file is named after `--name` or the output file.** With an
  authored loader it stays `DIAG.BIN`, which existing listings load.
- **There is no screen unless one is given.** A tape gets a test card to cover a
  wait of minutes. A disk doesn't need one.
- **The ROM isn't silenced**, as it is on tape, because it prints nothing while
  it loads from disk.
- **CODE needs 159 bytes above the loader.** That was measured on the +3's own
  ROM: with the 98-byte loader, 24012 works and 24011 doesn't.

Programs filling 24012 to 65535 with a screen, and 23993 to 65535 without one,
started through the +3's menu with every byte correct in Emu198x and MAME 0.289.
Neither has been tried on a real +3.

## The extra memory banks (2026-12-24)

`--bank` puts files in the 128K's other RAM banks, here and on tape
(build198x/build198x#219). The owner asked for bank 7 to be included, and for
the design to follow what the machine does.

**What the machine does**, traced in MAME 0.289 and read from the ROMs:

- +3 BASIC loads every file into bank 0, whatever is paged in. So each one goes
  there first, and a short routine moves it.
- +3DOS keeps 4K of cache in bank 1. Before bank 1 is filled, the loader calls
  `DOS SET 1346` to turn the cache off.
- +3DOS keeps its workspace in bank 7, above the second screen, and needs that
  bank for every call. While loading files it touched nothing below &DB00.
- The +2A and +3's interrupt routine counts the disk motor down in bank 7, at
  &E600.

**So a bank 7 that goes past the second screen is moved last**, with interrupts
off and the motor stopped, and the program starts that way. Until then it waits
in bank 0, if those addresses are free there.

**Commercial games made the same choice.** *Chase H.Q.*, *Midnight Resistance*
and *Total Recall* fill most or all of bank 7 and read the disk with their own
code. *Starglider 2* and *Hero Quest* use +3DOS and leave it bank 7.

**When bank 0 is in use at those addresses, our own code reads bank 7**
(build198x/build198x#222). +3DOS loads everything else first. A 270-byte
routine, `plus3_reader.asm`, then reads the last file's sectors from the
controller into place. It is used only for these disks, so others don't change.

- That file has no +3DOS header, so its bytes start on a sector boundary.
- A sector that fails turns the border red and is tried again without limit.
  Putting a readable disk back lets loading carry on.
- The reader assumes drive A and this one disk layout.

Every byte arrived in Emu198x and MAME from a disk that filled banks 1, 3, 4, 6
and 7, and from one that filled banks 0, 1, 3, 4 and 6 and the second screen.
The same was true of disks that filled all six banks, with the CODE at 32768 and
at 24600. With a sector marked as damaged, both emulators showed the red border,
and Emu198x finished loading once a good disk replaced it.

## Out of scope

Other geometries, boot-sector code,
EDSK writing, disk editing and general-purpose mastering remain outside.
