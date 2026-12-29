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

## The MSX (2026-12-26, build198x/build198x#236)

`--machine microsoft-msx1` makes a 16K or 32K cartridge at `$4000`, as a bare
`.rom`, the form MSX emulators and EPROM programmers take. It completes the
MSX's media, with its tapes and [disk](demand-gate-msxdos.md).

- **The header is the MSX's own**: `AB`, then the address of the start-up. Programs
  start at `$4040`. One that loads at `$4000` with its own header is used as it is.
- **The start-up does little.** The MSX has set itself up by the time it starts a
  cartridge. It has only switched in the half at `$4000`, though, so for a 32K
  cartridge the start-up switches in the rest, with the routine the *MSX Technical
  Data Book* gives. A 16K one goes straight to the program.
- **It can hold BASIC.** The header has a place for a stored program, which the MSX
  runs from the cartridge at `$8010`. The tool moves each line's link to suit.
  Line numbers in `GOTO` and the like stay as numbers. The Data Book says that is
  slower than addresses, but it works, and the listing stays as written.
- **BASIC goes in the second half of a 32K file.** It has to be at `$8000`, and a 16K
  ROM file can't say so: Emu198x put one at `$4000`. The first half has a header with
  nothing to start. Without that, MAME put the file somewhere else.

In MAME, with the machines' own ROMs, a full 32K program started with every byte
right on a Toshiba HX-10, a Sony HB-10P, HB-55P and HB-F700P, a Panasonic CF-3300
and a Philips NMS 8255, and a full 16K one on four of them. A listing using `GOSUB`,
`FOR`, `READ` and `DATA` ran on the HX-10, HB-55P, CF-3300 and NMS 8255. In
Emu198x, as an HX-10, both sizes and the listing ran. None has been run on a real
MSX, or knowingly in a slot expander.

## The Master System (2026-12-28)

`--machine sega-master-system` makes a 32K to 512K ROM with the header that the
console's start-up ROM checks. Full House had a script of its own for this.

- **The program is the ROM from address 0**, where the console starts it. There is
  no start-up to add, and no load address or entry to give.
- **The checksum leaves out the whole header.** Sega's *Software Reference Manual
  for the Sega Mark III* (1986) says only the checksum's own two bytes are left out.
  Three start-up ROMs turned down a cartridge made that way, and started one made
  this way. So did the games: of 81 released ones with a header, 80 have the sum
  this gives for the size their header names.
- **32K is the smallest size.** A smaller ROM keeps its header somewhere else, and
  padding to 32K does the same job. There is no 48K, because the start-up ROMs
  include the header in that size's sum.
- **A 512K cartridge says 256K**, as 11 of the 13 released 512K games in the sample
  do. The console then checks only that much.
- **The region is always export.** The three start-up ROMs refuse a Japanese one.
- **Bytes in the header's place are refused**, unless they are blank or a header.
  Replacing someone's code there would break their program without saying so.

In MAME, cartridges of all five sizes started with the start-up ROM v1.3 from 1986,
and with the two that have Alex Kidd (1990) and Sonic (1991) built in. Changing one
byte of a 32K one stopped it starting on all three. The European v2.0 ROM started everything
there, even cartridges with no header, and why is not known. None has been run on a
real console.

## Out of scope

Bank-switched cartridges such as EasyFlash and the MSX's MegaROMs, Ultimax
cartridges, BASIC programs for the Commodores, programs copied to RAM before they
start, loading screens, and raw C64 ROM files for an EPROM programmer.

## The Mega Drive (2026-12-29, build198x/build198x#61)

`--machine sega-mega-drive` finishes a ROM of up to 4 MB. It is the last step of
building a game with a program for each of the console's two processors. A build
script runs the earlier ones, because Build198x is a set of tools and doesn't run
Asm198x.

- **The program supplies the header.** Most of it is the author's to say: the title,
  the copyright, the controllers, the regions. The tool only fills in what depends
  on the finished file: where the ROM starts and ends, and the checksum. It refuses
  a program without `SEGA` at `$100`, which later consoles check for.
- **The checksum is the sum of the words from `$200` to the end**, padding included,
  as Sega's *Genesis Software Manual* gives it. Of 90 games
  and homebrew ROMs, picked at random after leaving out marked hacks, prototypes
  and bad dumps, 68 have exactly that sum.
- **Padding is `$FF`**, as the manual asks.
- **Sizes are powers of two, from 128K.** 75 of the 90 are. The odd sizes that real
  cartridges came in aren't offered, because padding to the next size does the job.
- **4 MB is the limit.** Past that, a cartridge needs hardware to switch banks.

A two-processor example ran in Emu198x 0.75.1 and MAME as a Japanese, an American
and a European console. It also passed the American start-up ROM in MAME, which
showed nothing when the header was spoiled. No real console has run it.
