# Real-hardware test pack

These tapes, disks and cartridges check whether media made by Build198x loads on
a real Spectrum, CPC, MSX, Master System, Mega Drive, NES, Atari ST, Amiga, C64,
VIC-20 or BBC Micro. Each one loads, compares every byte of a known pattern, and shows PASS in
green or FAIL in red.

**[Test on real machines](https://build198x.github.io/hardware/)** has the
downloads, how to start each one, and the results so far.

When someone [reports a result](https://github.com/build198x/build198x/issues?q=label%3A%22hardware+test%22),
add it to `src/data/hardware-tests.ts` in
[the website's repository](https://github.com/build198x/build198x.github.io).

## Building the pack

```sh
python3 hardware-tests/build.py
```

It needs `asm198x` 0.0.124 or later and `build198x` 0.15.1 or later, and writes to `target/hardware-test-pack/`.
With `--damage`, every file has one wrong byte, so each should say FAIL. Use it
to check the tests themselves after changing them.

| File | What it holds |
|---|---|
| `build.py` | Makes the patterns and pictures, and calls Build198x. It draws the letters for the Master System, Mega Drive, NES and Amiga too |
| `check-z80.asm`, `check-6502.asm` | Compare the pattern and print the result |
| `st.asm`, `amiga.asm`, `nes.asm` | Do all of that on the Atari ST, Amiga and NES |
| `mega-drive.asm`, `mega-drive-z80.asm` | Do it on the Mega Drive's two processors. The Z80 checks its own memory, answers the 68000 and beeps |
| `spectrum.asm`, `cpc.asm`, `msx.asm`, `sms.asm`, `c64.asm`, `vic20.asm`, `bbc.asm` | Print text and colour the screen on each machine |
