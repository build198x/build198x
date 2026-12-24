# Master a C64 cartridge that starts at power-on

**Status:** Active.

**Decided:** 2026-12-24.

`build198x crt` makes a plain 8K or 16K cartridge from a program assembled to
run in its ROM. The owner asked for it to complete the C64's media, with the
[disk](demand-gate-d64.md) and the [tape](demand-gate-tape-master.md). No game
was waiting for it.

`format198x-commodore-c64-crt` owns the file's layout. This tool decides what
goes in the ROM.

## Choices

- **The tool writes the header and the start-up.** The C64 jumps into a
  cartridge before it sets itself up. The start-up calls the KERNAL's own reset
  routines in their usual order, so the program finds the machine it would find
  at power-on. It takes 32 bytes, so programs start at `$8020`.
- **RESTORE does nothing.** The header sends it to the KERNAL's return from
  interrupt.
- **A program with its own header is used as it is**, for those that want to do
  either differently.
- **The size follows from the program**: 8K if it ends by `$9FFF`, otherwise
  16K. Unused bytes are `$FF`, as in an erased ROM.
- **A 16K cartridge is one 16K block in the file.** All 269 full 16K plain
  cartridges in a sample of 531 real ones do that, and VICE's loader refuses
  two 8K blocks, going by its source. MAME 0.289's loader needs two, so it can't
  start this file.

A full 16K cartridge started with every byte right in Emu198x. The same ROM,
split into two blocks for the test, did the same in MAME, and so did an 8K
cartridge as made. None has been run in VICE or on a real C64.

## The VIC-20 (2026-12-24)

`--machine commodore-vic-20` makes an 8K cartridge at `$A000`. The same choices
hold, with `A0CBM` as the header's mark and programs starting at `$A020`. RESTORE
has to be acknowledged, or the VIC-20 ignores the next press, so the header sends
it to two instructions that do that and return.
[The tape's record](demand-gate-tape-master.md) covers the rest.

## Out of scope

Bank-switched cartridges such as EasyFlash, Ultimax cartridges, BASIC programs,
programs copied to RAM before they start, loading screens, and raw C64 ROM files
for an EPROM programmer.
