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

## Out of scope

Programs in the 128K's other banks, for now. Other geometries, boot-sector code,
EDSK writing, disk editing and general-purpose mastering remain outside.
