# Workflow baseline, 0.2.17 and 0.2.18 (#65)

The result of [the audit plan](2026-11-30-workflow-audit.md). Evidence and the
scripts used are in [`2026-11-30-workflow-baseline/`](2026-11-30-workflow-baseline/)
and [`2026-11-30-workflow-baseline.json`](2026-11-30-workflow-baseline.json).

## Summary

- On all five packaged hosts, the published 0.2.18 archives build Meteor
  Storm's tape, Signal's disk and all 241 curriculum BASIC programs into
  **byte-identical output**, and pass every check.
- Outside readers confirm the output is correct, not just unchanged: the
  Spectrum ROM loads the tape in MAME, `xdftool` reads the disk, Kickstart 1.3
  boots it and runs Signal, and every BASIC program loads through the machine's
  own loader and reads back as its source.
- The audit found one data-loss bug, #107 (commands could replace their own
  input), fixed in 0.2.18, and one release fault, a cancelled release (#105).
- **The curriculum can move its pin from 0.2.9 to 0.2.18.** See the last section.

## What was run

| | |
|---|---|
| Release audited | 0.2.17 ([run 46402565506](https://github.com/build198x/build198x/actions/runs/46402565506)), then 0.2.18 ([run 46405805523](https://github.com/build198x/build198x/actions/runs/46405805523)) |
| Hosts | Linux x86-64 and ARM64, macOS Apple Silicon and Intel, Windows x86-64; each installs the release archive from its Releases page and checks its SHA-256 |
| Inputs | `code198x/code-samples` at `b8013a2e`; Meteor Storm's CODE and Signal's executable assembled once with Asm198x 0.0.78 |
| Workflows | Meteor Storm unit 36 (`image`, `basic`, `tape`); Signal unit 16 (`adf`, `build198x-adf master`); every curriculum BASIC listing (1,039 Spectrum and 532 C64 linted, 241 units built) |

## Results by kind of evidence

Only **independent** results speak to correctness. The committed screen and
disk were themselves made by Build198x, so matching them only shows the output
is **unchanged**.

### On every host (CI)

| Evidence | 0.2.17 | 0.2.18 |
|---|---|---|
| Same bytes on all five hosts | 247 of 247 outputs | 247 of 247 outputs |
| independent: SCREEN$ decodes to the source picture; both tapes have the blocks the ROM's LOAD expects | 15 of 15 | 15 of 15 |
| control: each comparison fails on a deliberately wrong input | 20 of 20 | 20 of 20 |
| sibling: tape agrees with Asm198x's blocks; Format198x's checker accepts the disk | 10 of 10 | 10 of 10 |
| unchanged: screen and disk match the committed files | 10 of 10 | 10 of 10 |
| behaviour: commands keep their own contracts | 125 of 145 (the four #107 cases fail on each host) | 145 of 145 |

0.2.17 and 0.2.18 produce byte-identical output: the #107 fix changed no
output.

### On the machine (macOS, 0.2.18 outputs)

Every output is identical on all hosts, so one run covers them all.

| Output | Read by | Result | Control |
|---|---|---|---|
| Meteor Storm tape, authored and generated loaders | the official 48K ROM in MAME 0.289 | all 6,912 screen bytes and 11,757 CODE bytes arrive; ERR_NR `$FF` | a flipped parity byte gives ERR_NR `$1A` ("R Tape loading error"); a changed CODE byte is caught |
| Signal disk | `xdftool` (amitools) | lists `signal` and `s/startup-sequence`, reads back the exact executable; `bitmap info` counts the 15 blocks expected | rejects damaged root, bitmap and data checksums |
| Signal disk | Kickstart 1.3 (315093-02), run in Emu198x 0.48.5 | the ROM boots the disk and runs the startup-sequence. The CPU runs Signal's code: every instruction byte matches the file and all 65 relocations are consistent | — |
| 178 Spectrum BASIC tapes, as released (auto-running) | the 48K ROM's own tape loader in MAME | all 178 load with no error; the program area equals the file byte for byte | a changed byte with stale parity gives "R Tape loading error"; with parity fixed, the byte comparison catches it |
| 63 C64 BASIC programs | the C64's own `LOAD"…",8,1` through the KERNAL and 1541 drive ROMs in MAME, from a D64 written by VICE's `c1541` | all 63 load at the file's own load address; memory equals the file byte for byte, link pointers included | a file with the wrong load address is caught |
| all 241 BASIC programs | keyword tables read from the official 48K and C64 BASIC ROMs, spacing per the ROM disassembly | all 241 read back as their source | a swapped token, or any one spacing rule broken, is caught |
| 79 programs short enough for one screen (35 Spectrum, 44 C64) | the ROM's own `LIST` in MAME, read off the screen | all 79 match the source and the ROM-table reading | a swapped token shows on screen and is caught |

Every BASIC program goes through its machine's own loader, so the tape header
or load address Build198x wrote is tested as well as the program. Reading the
listing back is split: the ROM keyword tables cover all 241, and the ROM's own
`LIST` runs on the 79 that fit one screen, as a check that the spacing rules
used for all 241 match the ROM. For `LIST` on the Spectrum, the 35 programs
were rebuilt without auto-run so they would not start; their program bytes
equal the released ones. For `LIST` on the C64, the program bytes were placed
in memory directly, so `LIST` follows Build198x's own line links unrepaired.

The Spectrum and BASIC checks use MAME, which shares no code with the family.
MAME's typing occasionally garbled a command (3 in about 110); those runs
were repeated. The Amiga boot uses Emu198x as hardware, but Kickstart decides whether
the disk boots. MAME's A500 needs a keyboard ROM (`6570-036`) that isn't in the
local MAME library.

What `xdftool` can't see: it doesn't check the boot block checksum, a live
block marked free, or the OFS next-block links. The Kickstart boot covers the
first; Format198x's checker covers the others (sibling evidence only).

## Findings

| # | Finding | Status |
|---|---|---|
| 1 | `adf master`, `adf create`, `image --force` and `basic` could replace their own input and exit 0 | fixed in 0.2.18 (#107, #108) |
| 2 | The two tags of a release share a commit, so one release run's package checks cancelled the other's; `build198x-adf` 0.2.17 didn't publish until rerun | fixed (#105); not yet exercised by an overlapping release |
| 3 | `adf master` and `adf create` replace an existing disk without `--force`; `image` and `tape` refuse | needs a decision (#113): curriculum Makefiles rebuild disks in place |
| 4 | The same failure gets different exit codes: a missing input exits 3 from `image` and `tape`, 1 from `basic` and `adf` | #114 |
| 5 | Install docs: GitHub's "Latest" badge is on the ADF-only release, so the README's Releases link points newcomers at the wrong tool. The installer scripts appear only in release notes. The README gives no Windows or PATH guidance | #115 |
| 6 | macOS binaries are only ad-hoc signed. Downloaded in a browser, Gatekeeper blocks them; Homebrew installs don't hit this. Windows SmartScreen likely does the same for the unsigned `.exe` (not tested) | needs a decision (#116): document the workaround, or sign and notarise |

The docs walk-through on macOS ran every README example as written; all worked,
and the first output arrived 3 seconds after starting the download. Windows and
Linux were exercised only through CI, so findings 5 and 6 need a person on
those systems.

### For other projects

- **code-samples:** unit 36 assembles with `--dialect pasmo`, which Asm198x
  0.0.78 reports as deprecated. Its `cat` of three tape files can become
  `build198x tape --basic loader.bas …`, which produces byte-identical output.
- **Asm198x:** `--tap` names the header after the `-o` argument as written, so
  an absolute path gives a header named `/private/t`. This may be faithful to
  Pasmo; worth checking against the reference.
- **Code198x / Emu198x:** Signal's title screen shows a garbled red row along
  the bottom in Emu198x 0.48.5. The website's capture shows only a fragment
  there, so the text is probably mid-draw. Not a Build198x issue.

## The curriculum pin

`code-samples` pins Build198x **0.2.9**, and its CI uses only `basic lint`
and `basic`. With 0.2.18:

- `basic lint` passes the whole curriculum corpus on all five hosts;
- all 241 unit builds succeed, with identical bytes on every host;
- every built program loads through its machine's own loader, byte for byte;
- every built program reads back as its source through the ROMs' own keyword
  tables, and the 79 short ones through the ROM's own `LIST`.

So moving the pin to 0.2.18 is safe for the checks the curriculum runs. The
change belongs to `code-samples` and the website.

## After each release (step 6)

This section first proposed the audit as a gate before the Homebrew update. We
chose a check that doesn't block instead (#188). It runs after the archives
publish, so it can't stop a bad release, and a runner or network failure would
stall a good one. If it catches a real fault, reconsider making it a gate.

1. `audit-workflows.yml` runs by itself once `build198x` and `build198x-adf` are
   both published at a version. A failure opens an issue. The `smoke-package.sh`
   check still runs before a release publishes.
2. Keep the on-machine checks (MAME, `xdftool`, Kickstart) out of CI for now:
   they need ROMs that can't be redistributed. Run them by hand before moving a
   curriculum pin.
