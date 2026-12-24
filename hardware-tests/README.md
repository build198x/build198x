# Real-hardware test pack

These tapes, disks and cartridges check whether media made by Build198x loads on
a real machine. Each one checks itself: it loads, compares every byte of a known
pattern, and shows the answer.

- **PASS and green:** it all arrived.
- **FAIL and red:** some of it was wrong. The screen gives how many bytes, and
  the address of the first, both in hexadecimal.
- **Anything else** (an error message, a hang, a crash, a wrong picture) is a
  failure too, and just as useful to know about.

So far they have only been run in emulators.

[Download the pack](https://github.com/build198x/build198x/releases/download/build198x-v0.12.2/build198x-hardware-test-pack.zip), made with Build198x 0.12.2,
or [build it yourself](#building-the-pack).

## Running them

Start with the machine switched off and on again.

| File | Machine | To start it | Loading picture | Takes about |
|---|---|---|---|---|
| `spectrum-48k.tap` | Any 48K or 128K Spectrum | `LOAD ""`, or Tape Loader on a 128K model | 8 colour bars | 2 minutes |
| `spectrum-128k.tap` | 128K, +2, +2A, +3 | Tape Loader, or Loader on a +2A or +3 | 8 colour bars | 3 minutes |
| `spectrum-plus3.dsk` | +3 | Loader | 8 colour bars | 30 seconds |
| `spectrum-plus3-all-banks.dsk` | +3 | Loader | 8 colour bars | 90 seconds |
| `cpc.cdt` | CPC 464, or another CPC with a cassette deck | `RUN"`, then PLAY and any key | Black, red, green, white | 5 minutes |
| `cpc.dsk` | CPC 664, 6128, or a 464 with a disc drive | `RUN"DISC` | Black, red, green, white | 15 seconds |
| `c64.tap` | Commodore 64 | SHIFT and RUN/STOP, then PLAY | None: the screen is blank | 2 minutes |
| `c64.d64` | Commodore 64 with a 1541 | `LOAD"*",8`, then `RUN` | 16 colour bars | 90 seconds |
| `c64-8k.crt` | Commodore 64 | Switch on | None | At once |
| `c64-16k.crt` | Commodore 64 | Switch on | None | At once |
| `bbc.uef` | BBC Model B | `*TAPE` if it has a disc system, then `CHAIN ""` | Coloured rows | 2 minutes |
| `bbc.ssd` | BBC Model B or B+ with Acorn's DFS | Hold SHIFT, press BREAK, let go of SHIFT | Black, red, yellow, white | 10 seconds |

Pictures are described from left to right. On a 664 or 6128, type `|TAPE` before
`RUN"` to load the tape.

**If you can only try one, try `spectrum-plus3-all-banks.dsk` on a +3 with its
own 3-inch drive.** Its loader reads the disk controller directly, so it depends
on how a real drive behaves. A red border *while it loads* means that it can't
read part of the disk and is trying again.

A real drive or cassette deck is the best test. A floppy emulator such as a
Gotek, or a tape file played into the EAR socket, is still worth doing, but say
which you used.

## Reporting a result

[Open an issue](https://github.com/build198x/build198x/issues/new?template=hardware-test.yml) with:

- the file, and the Build198x version it was made with
- the machine and model, with any add-ons
- how it was loaded: a real disk or tape, or the device you used
- what happened, with the numbers from a FAIL. A photo of the screen helps

Passes are worth reporting as well.

## Building the pack

```sh
python3 hardware-tests/build.py
```

It needs `asm198x` and `build198x`, and writes to `target/hardware-test-pack/`.
With `--damage`, every file has one wrong byte, so each should say FAIL. Use it
to check the tests themselves after changing them.

| File | What it holds |
|---|---|
| `build.py` | Makes the patterns and pictures, and calls Build198x |
| `check-z80.asm`, `check-6502.asm` | Compare the pattern and print the result |
| `spectrum.asm`, `cpc.asm`, `c64.asm`, `bbc.asm` | Print text and colour the screen on each machine |
