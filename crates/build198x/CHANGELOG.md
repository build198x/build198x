# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.15.1](https://github.com/build198x/build198x/compare/build198x-v0.15.0...build198x-v0.15.1) - 2026-12-29

### Added

- *(crt)* finish Mega Drive cartridges

## [0.15.0](https://github.com/build198x/build198x/compare/build198x-v0.14.2...build198x-v0.15.0) - 2026-12-28

### Added

- show a loading picture on Amiga disks

### Fixed

- *(image)* [**breaking**] keep the bars around an Amiga picture plain

## [0.14.2](https://github.com/build198x/build198x/compare/build198x-v0.14.1...build198x-v0.14.2) - 2026-12-28

### Added

- make Atari ST disks that start by themselves

## [0.14.1](https://github.com/build198x/build198x/compare/build198x-v0.14.0...build198x-v0.14.1) - 2026-12-28

### Added

- *(crt)* make Master System cartridges the console will accept
- *(tiles)* convert art for the Master System

## [0.14.0](https://github.com/build198x/build198x/compare/build198x-v0.13.0...build198x-v0.14.0) - 2026-12-26

### Added

- put MSX programs and BASIC listings on a cartridge
- make an MSX disk that starts by itself
- show a loading screen from an MSX tape
- put MSX programs and BASIC listings on tape

## [0.13.0](https://github.com/build198x/build198x/compare/build198x-v0.12.2...build198x-v0.13.0) - 2026-12-24

### Added

- put VIC-20 programs on tape, disk and cartridge

## [0.12.2](https://github.com/build198x/build198x/compare/build198x-v0.12.1...build198x-v0.12.2) - 2026-12-24

### Added

- fill banks 0 and 7 together from a +3 disk

## [0.12.1](https://github.com/build198x/build198x/compare/build198x-v0.12.0...build198x-v0.12.1) - 2026-12-24

### Added

- *(spectrum)* fill the 128K's extra memory banks from tape and +3 disk

## [0.12.0](https://github.com/build198x/build198x/compare/build198x-v0.11.2...build198x-v0.12.0) - 2026-12-24

### Added

- *(plus3)* write the loader and show a loading screen

## [0.11.2](https://github.com/build198x/build198x/compare/build198x-v0.11.1...build198x-v0.11.2) - 2026-12-24

### Fixed

- *(basic)* say how to start a C64 BASIC tape

## [0.11.1](https://github.com/build198x/build198x/compare/build198x-v0.11.0...build198x-v0.11.1) - 2026-12-24

### Added

- *(crt)* make C64 cartridges that start at power-on
- *(tape)* put C64 programs on tape

## [0.11.0](https://github.com/build198x/build198x/compare/build198x-v0.10.1...build198x-v0.11.0) - 2026-12-23

### Added

- *(d64)* make a C64 disk that starts its program

## [0.10.1](https://github.com/build198x/build198x/compare/build198x-v0.10.0...build198x-v0.10.1) - 2026-12-23

### Fixed

- open 82-cylinder Amiga disk images

## [0.10.0](https://github.com/build198x/build198x/compare/build198x-v0.9.1...build198x-v0.10.0) - 2026-12-23

### Added

- *(amsdos)* make an Amstrad CPC disc that RUN"DISC starts
- *(tape)* show a loading screen on an Amstrad CPC tape
- *(basic)* put Amstrad CPC BASIC listings on tape

## [0.9.1](https://github.com/build198x/build198x/compare/build198x-v0.9.0...build198x-v0.9.1) - 2026-12-23

### Added

- *(dfs)* make a BBC Micro disc that starts with SHIFT and BREAK

## [0.9.0](https://github.com/build198x/build198x/compare/build198x-v0.8.5...build198x-v0.9.0) - 2026-12-23

### Added

- *(tape)* show a loading screen while a BBC Micro tape loads
- *(tape)* put BBC Micro machine code on a tape

### Dependencies

- *(deps)* move to the Spectrum TAP crate that refuses overlong blocks

## [0.8.5](https://github.com/build198x/build198x/compare/build198x-v0.8.4...build198x-v0.8.5) - 2026-12-23

### Added

- *(tape)* master Amstrad CPC tapes that load on an unmodified machine

## [0.8.4](https://github.com/build198x/build198x/compare/build198x-v0.8.3...build198x-v0.8.4) - 2026-12-22

### Added

- *(hdf)* master Amiga FFS data disks from host files

## [0.8.3](https://github.com/build198x/build198x/compare/build198x-v0.8.2...build198x-v0.8.3) - 2026-12-22

### Added

- *(tiles)* decode and preview NES art and rebuild on edits
- *(tiles)* convert NES block sheets and hardware sprites
- *(tiles)* convert NES screens and fonts into one tile bank

## [0.8.2](https://github.com/build198x/build198x/compare/build198x-v0.8.1...build198x-v0.8.2) - 2026-12-21

### Added

- *(mediaspec)* describe NES tile banks, palette regions and hardware sprites

### Fixed

- preserve sprite codes when adding NES profiles

## [0.8.1](https://github.com/build198x/build198x/compare/build198x-v0.8.0...build198x-v0.8.1) - 2026-12-16

### Added

- let a page run a BASIC listing that isn't laid out as LIST shows it

## [0.8.0](https://github.com/build198x/build198x/compare/build198x-v0.7.0...build198x-v0.8.0) - 2026-12-16

### Added

- build BASIC listings in the browser
- catch a space between PROC or FN and its name

## [0.7.0](https://github.com/build198x/build198x/compare/build198x-v0.6.0...build198x-v0.7.0) - 2026-12-16

### Added

- build BBC BASIC listings into tapes a BBC Micro loads:
  `build198x basic hello.bas --machine acorn-bbc-micro -o hello.uef`, then
  `CHAIN ""` on the machine. `basic lint` checks BBC listings too. It follows
  BASIC II on a Model B.

## [0.6.0](https://github.com/build198x/build198x/compare/build198x-v0.5.2...build198x-v0.6.0) - 2026-12-15

### Added

- keep an indexed PNG's palette in its own order

## [0.5.2](https://github.com/build198x/build198x/compare/build198x-v0.5.1...build198x-v0.5.2) - 2026-12-15

### Added

- reduce enlarged pixel art to its own size, on the command line and in the browser

## [0.5.0](https://github.com/build198x/build198x/compare/build198x-v0.4.3...build198x-v0.5.0) - 2026-12-05

### Added

- write raw Amiga bitplanes for INCBIN, and keep art at its own size

### Dependencies

- *(deps)* bump format198x-commodore-amiga-ilbm to 0.1.3

### Fixed

- keep an Amiga image's own colours when it has no more than the palette holds

## [0.4.3](https://github.com/build198x/build198x/compare/build198x-v0.4.2...build198x-v0.4.3) - 2026-12-03

### Added

- write sprite bytes for an assembler with build198x image sprite
- encode sprites in the browser with @build198x/web
- encode lint-clean art as Spectrum sprite bytes

## [0.4.2](https://github.com/build198x/build198x/compare/build198x-v0.4.1...build198x-v0.4.2) - 2026-12-03

### Fixed

- publish @build198x/web with every build198x release

## [0.4.1](https://github.com/build198x/build198x/compare/build198x-v0.4.0...build198x-v0.4.1) - 2026-12-03

### Added

- report where an image breaks what the machine can show

## [0.4.0](https://github.com/build198x/build198x/compare/build198x-v0.3.3...build198x-v0.4.0) - 2026-12-01

### Changed

- **Breaking:** every command now exits with the same code for the same kind
  of failure, so a script can act on the code alone. `build198x --help` prints
  the table:

  | Code | Meaning |
  |---|---|
  | 0 | success |
  | 1 | a check ran and said no: `verify` found damage, or `basic lint` found listings unlike LIST |
  | 2 | usage or argument error |
  | 3 | an input is missing, unreadable or in the wrong format |
  | 4 | the input is valid, but the output can't be built from it |
  | 5 | the output exists (without `--force`) or can't be written |
  | 6 | some inputs of a batch succeeded and some failed (`image`) |

  These codes moved:
  - `adf`: a missing input or a corrupt disk exits 3, a full disk or a path
    that isn't on the disk exits 4, and an output that exists, can't be
    written or names one of the inputs exits 5. A name AmigaDOS refuses exits
    2. All of these exited 1 before. `verify` still exits 1 for a damaged disk.
  - `basic`: a missing listing, or one that won't build, exits 3, and an output
    it can't write exits 5 (both were 1). In `basic lint`, an unreadable
    listing exits 3 and a failed `--fix` rewrite exits 5 (both were 1);
    findings still exit 1.
  - `plus3` and `tape`: an input they can't use (a listing that won't build,
    empty CODE, a SCREEN$ of the wrong length) exits 3 (was 4). In `tape`, a
    colour above 7, an entry point outside the CODE or a load address of 0
    exits 2 (was 4).
  ([#114](https://github.com/build198x/build198x/issues/114))

- **Breaking:** `basic` no longer replaces an existing output on its own.
  Building over one now needs `--force`; without it the command exits 5 and
  leaves the file untouched, as every other command already did. To keep
  rebuilding in place, start the Makefile rule with `rm -f $@`. That works
  with older releases too, which reject `--force` as an unknown flag.
  ([#114](https://github.com/build198x/build198x/issues/114))

## [0.3.3](https://github.com/build198x/build198x/compare/build198x-v0.3.2...build198x-v0.3.3) - 2026-12-01

### Added

- The first release with signed macOS binaries. They are signed with a
  Developer ID and notarised by Apple. Run a downloaded binary from Terminal:
  macOS won't open a downloaded command-line binary from Finder, however it
  is signed. 0.3.1 and 0.3.2 were meant to ship them, but neither release
  published any binaries. The tool behaves exactly as in 0.3.0. ([#116](https://github.com/build198x/build198x/issues/116))

## [0.3.2](https://github.com/build198x/build198x/compare/build198x-v0.3.1...build198x-v0.3.2) - 2026-11-30

### Added

- The first release with signed macOS binaries. They are signed with a
  Developer ID and notarised by Apple. 0.3.1 was meant to ship them, but its
  release stopped before publishing any binaries. The tool behaves exactly as
  in 0.3.0. ([#116](https://github.com/build198x/build198x/issues/116))

No binaries were published for 0.3.2 either: the binaries were built, signed
and checked, but GitHub refused the final publishing step. The signed binaries
ship with 0.3.3.

## [0.3.1](https://github.com/build198x/build198x/compare/build198x-v0.3.0...build198x-v0.3.1) - 2026-11-30

### Added

- The macOS binaries are signed with a Developer ID and notarised by Apple.
  Apple can't attach its approval to a bare command-line binary, so macOS
  checks it online the first time the binary runs. Homebrew and installer
  users were never blocked and notice no change.
  ([#116](https://github.com/build198x/build198x/issues/116))

No binaries were published for 0.3.1: a release check failed on Windows and
stopped the release before anything shipped. The signed binaries ship with
0.3.3.

## [0.3.0](https://github.com/build198x/build198x/compare/build198x-v0.2.18...build198x-v0.3.0) - 2026-11-30

### Changed

- **Breaking:** `adf master` and `adf create` no longer replace an existing disk on their own.
  Building over one now needs `--force`; without it the command exits 5 and
  leaves the disk untouched, as `image` and `tape` already did. An input is
  never replaced, even with `--force`.

  To keep rebuilding in place, delete the old disk first (a Makefile rule can
  start with `rm -f $@`), or pass `--force`. Older releases reject `--force`
  as an unknown flag, so `rm -f` is the choice for files shared across
  versions. ([#113](https://github.com/build198x/build198x/issues/113))

## [0.2.18](https://github.com/build198x/build198x/compare/build198x-v0.2.17...build198x-v0.2.18) - 2026-11-30

### Fixed

- No command replaces its own input any more. Before, `adf game -o game`
  turned the executable into a disk, `adf create` could overwrite a file it
  was adding, `image art.png -o art.png --force` replaced the source picture,
  and `basic` replaced a listing named with the output's extension, all
  exiting 0. Each now refuses, with its usual failure exit code, and writes
  nothing. `--force` still replaces an existing output, never an input.
  `tape`, `plus3` and `adf extract` already refused this.
  ([#107](https://github.com/build198x/build198x/issues/107))

## [0.2.17](https://github.com/build198x/build198x/compare/build198x-v0.2.16...build198x-v0.2.17) - 2026-11-30

### Changed

- No change in behaviour. This release keeps `build198x` in step with
  `build198x-adf` 0.2.17.

## [0.2.16](https://github.com/build198x/build198x/compare/build198x-v0.2.15...build198x-v0.2.16) - 2026-11-30

### Changed

- No change in behaviour. This release keeps `build198x` in step with
  `build198x-adf` 0.2.16. It is built with Rust 1.100.1 and the Spectrum TAP
  library 0.2; `build198x tape` output is byte-for-byte unchanged.

## [0.2.15](https://github.com/build198x/build198x/compare/build198x-v0.2.14...build198x-v0.2.15) - 2026-11-07

### Added

- Build a bootable ZX Spectrum tape with `build198x tape --machine sinclair-zx-spectrum --code game.bin --load-address 32768 -o game.tap`. The tape includes an auto-running BASIC loader, a loading screen and the CODE. Supply your own screen with `--screen`, or your own loader with `--basic`; otherwise it generates both.
- Check CODE placement against a 16K or 48K machine before writing. Existing outputs require `--force`, and an output cannot overwrite an input.

### Fixed

- Keep an oversized loader's minimum load address outside Spectrum memory, avoiding an arithmetic overflow or a wrapped address.

## [0.2.14](https://github.com/build198x/build198x/compare/build198x-v0.2.13...build198x-v0.2.14) - 2026-11-07

### Added

- `adf extract <disk.adf> <amiga-path> -o <host-path>` copies one file's exact
  bytes out of an ADF. Names match the way AmigaDOS matches them, ignoring
  case, and the report gives the spelling stored on the disk. The disk is only
  read; an existing host file is kept unless `--force` is given.
  ([#91](https://github.com/build198x/build198x/pull/91))
- `--hd` writes a 1760K high-density disk from `adf master` and `adf create`, for
  content that doesn't fit the 880K DD default. Only an HD drive reads one.
  ([#89](https://github.com/build198x/build198x/pull/89))

## [0.2.13](https://github.com/build198x/build198x/compare/build198x-v0.2.12...build198x-v0.2.13) - 2026-10-22

### Fixed

- Accept native AmigaDOS disks with data after the bitmap allocation map.
  Checks still reject damaged checksums, padding bits and block allocations.

## [0.2.12](https://github.com/build198x/build198x/compare/build198x-v0.2.11...build198x-v0.2.12) - 2026-10-16

### Changed

- Publish unsigned producer source-lock receipts beside native archives.
  Packaging requires the committed Cargo.lock to remain unchanged; native
  qualification checks source, lock, target, producer run and archive/executable
  identities before hosting. Receipts do not establish the compiled
  dependency/features graph or a signing identity. Conversion and mastering
  behaviour is unchanged.
  ([#66](https://github.com/build198x/build198x/pull/66))

## [0.2.11](https://github.com/build198x/build198x/compare/build198x-v0.2.10...build198x-v0.2.11) - 2026-10-14

### Added

- `build198x plus3` masters an authored BASIC loader and assembled CODE into a standard 180 KiB +3DOS disk. The +3 menu Loader runs `DISK`, which can load `DIAG.BIN` at the explicit CODE address.
- Text and JSON reports identify the output, autorun line and program lengths. Invalid input preserves existing output; replacing it requires `--force`.
- Disk framing and allocation use the shared Format198x DSK library. Other geometries, EDSK writing and custom boot sectors remain outside this command.

## [0.2.10](https://github.com/build198x/build198x/compare/build198x-v0.2.9...build198x-v0.2.10) - 2026-10-07

### Added

- Install native ARM64 Linux packages through Homebrew, alongside the existing
  x86-64 Linux and macOS packages. Both Linux architectures install the generated
  formula and check useful output before the tap is updated.
  ([#57](https://github.com/build198x/build198x/pull/57))

## [0.2.9](https://github.com/build198x/build198x/compare/build198x-v0.2.8...build198x-v0.2.9) - 2026-09-26

### Added

- **`statement-keyword`: a Spectrum lint rule for lines the ROM refuses**
  ([#54](https://github.com/build198x/build198x/pull/54)). After a line
  number, a colon or `THEN`, the 48K ROM expects a statement keyword. It
  refuses a statement that starts with a name, a number, a string, a function,
  `TO` or `THEN`. `build198x basic lint` now flags exactly those lines, `--fix`
  leaves them as written (and reports no spacing rules for them), and
  `build198x basic` refuses to build them. The rule was checked against
  34 lines typed into the genuine ROM, and its tests read what the ROM did from
  a committed fixture.

### Fixed

- **An oversized C64 program is now an error**
  ([#56](https://github.com/build198x/build198x/pull/56)). A program too big
  for BASIC memory (`$0801`–`$9FFF`) used to build without complaint and could
  neither LIST nor RUN. C64 line 0 is now accepted, as the C64 ROM does, and
  out-of-range line numbers get one message on both machines.

## [0.2.8](https://github.com/build198x/build198x/compare/build198x-v0.2.7...build198x-v0.2.8) - 2026-09-26

### Fixed

- **`build198x basic` writes Spectrum tapes that match the 48K ROM byte for
  byte.** It now requires `format198x-sinclair-zx-spectrum-bas` 0.1.2
  ([#51](https://github.com/build198x/build198x/pull/51),
  [#52](https://github.com/build198x/build198x/pull/52)); 0.2.7 shipped with
  0.1.0. Four things change in what a tape stores:
  - Spaces inside numbers and names are read as the ROM reads them: `1 000`
    is refused, and `a 1` is the variable `a1`.
  - INK, OVER and the other colour items after PLOT, DRAW and CIRCLE are
    tokenised.
  - Hidden numbers come from the ROM's own arithmetic, so `.5` is stored just
    under a half, as on the machine.
  - A bare `BIN` stores its hidden zero.

## [0.2.7](https://github.com/build198x/build198x/compare/build198x-v0.2.6...build198x-v0.2.7) - 2026-09-26

### Added

- **`build198x basic`: BASIC listings to loadable media.** Give it a listing
  and a machine and it writes what the machine loads: a Spectrum `.tap` with a
  BASIC header, or a C64 `.prg` at `$0801`
  ([#50](https://github.com/build198x/build198x/pull/50)):

  ```
  build198x basic game.bas --machine sinclair-zx-spectrum -o game.tap
  build198x basic game.bas --machine commodore-c64 -o game.prg
  ```

  A Spectrum tape autoruns from its first stored line unless you pass
  `--no-autorun`; `--name` sets the ten-character tape name. Tokenising
  comes from the published `format198x-sinclair-zx-spectrum-bas` and
  `format198x-commodore-c64-bas` crates.
- **`build198x basic lint`: is the listing what the machine would LIST?**
  Seven rules (`listing-form`, `stored-space`, `string-var-name`,
  `keyword-var-name`, `keyword-in-name`, `var-name-clash`, `line-order`) catch
  a listing that would come back different from the machine, or that would
  not run as written. `--fix` rewrites it into the listed form and drops
  blank lines, leaving an already-correct file byte-for-byte alone.
  `build198x basic` refuses to build a listing that fails. Where the ROM and a
  modern tool disagree, the ROM wins: the C64's `?` is stored as PRINT.
- **`build198x-adf`: protection bits.** `--protect <rwed>` sets the mastered
  program's permissions and `create --protect-file <dest>=<rwed>` sets an added
  file's; `e` matches AmigaDOS `protect <file> +e`.

## [0.2.6](https://github.com/build198x/build198x/compare/build198x-v0.2.5...build198x-v0.2.6) - 2026-08-28

### Added

- *(adf)* add recursive inspection and provenance manifests ([#42](https://github.com/build198x/build198x/pull/42))

## [0.2.5](https://github.com/build198x/build198x/compare/build198x-v0.2.4...build198x-v0.2.5) - 2026-08-28

### Other

- Version bump only; nothing in this tool changed. The workspace versions in
  lockstep, and the release exists for `build198x-adf`, which gets its first
  prebuilt binaries and Homebrew formula
  ([#37](https://github.com/build198x/build198x/pull/37)). `build198x adf` is
  unaffected — it has always been in this binary.

## [0.2.4](https://github.com/build198x/build198x/compare/build198x-v0.2.3...build198x-v0.2.4) - 2026-08-28

### Added

- **Installers, and a Homebrew tap.** A release carried platform archives and
  nothing to install them with: you had to find the right `.tar.xz`, check its
  hash, unpack it and put the binary on `PATH` by hand. Shell and PowerShell
  installers now ship alongside the archives, and a formula lands in
  `build198x/homebrew-tap`
  ([#31](https://github.com/build198x/build198x/pull/31)):

  ```
  brew install build198x/homebrew-tap/build198x
  ```

  The tool itself is unchanged — this release is how you get it, not what it
  does.

### Other

- `mediaspec198x` now tags and cuts its own release, and the binary release run
  answers only to `build198x-v*` tags
  ([#30](https://github.com/build198x/build198x/pull/30)). Nothing changes for
  this tool; a spec release can no longer start a CLI release.

## [0.2.3](https://github.com/build198x/build198x/compare/build198x-v0.2.2...build198x-v0.2.3) - 2026-08-27

### Fixed

- **`adf verify` called ordinary data disks corrupt.** Any disk whose
  boot-checksum field is zero was reported as `corrupt ADF: boot checksum`.
  AmigaDOS `Format` leaves that field zero until `Install` writes a bootstrap,
  so a plain data disk — including every disk `xdftool` produces — failed.
- **An ADF could only be filled halfway.** Mastering refused anything over about
  432K on an 880K floppy, because blocks were allocated upward from the root
  block and the lower half of the disk was never used. A single file now reaches
  about 865K — 98% of the media rather than 49%.

Both come from `format198x-commodore-amiga-adf` 0.3.0
([#22](https://github.com/build198x/build198x/pull/22)). Mastering output is
unchanged byte-for-byte.

### Other

- `mediaspec198x`, the media capability spec, is now published as its own crate
  rather than consumed from a git revision
  ([#17](https://github.com/build198x/build198x/pull/17)). Four orgs are told to
  consume it and cargo will not publish a crate that depends on a git revision,
  so the registry is the only route that serves them. No change to what this
  tool does.
- Tracks Rust 1.98.0 ([#21](https://github.com/build198x/build198x/pull/21)).

## [0.2.2](https://github.com/build198x/build198x/compare/build198x-v0.2.1...build198x-v0.2.2) - 2026-08-26

### Fixed

- consume the graduated format crates from crates.io, not a sibling path
- pin version alongside the format crate path deps

### Other

- follow the format crates to their org-prefixed names
- Merge branch 'main' into refactor/consume-format-crates
- consume the graduated format crates

## [0.2.1](https://github.com/build198x/build198x/compare/build198x-v0.2.0...build198x-v0.2.1) - 2026-07-10

### Added

- *(adf)* mirror the create verb into the build198x adf subcommand
- *(adf)* mirror verify and info into the build198x adf subcommand
- add FFS support and fix a protection bug that broke KS2.0+ boots
- make the ADF master correct for any file size and name set
- build198x adf — from-scratch bootable OFS floppy master

### Other

- consume format-commodore-amiga-adf from crates.io, not the workspace
- move main.rs test module to end of file
- extract the Amiga ADF writer into its own crate

## [0.2.0](https://github.com/build198x/build198x/releases/tag/build198x-v0.2.0) - 2026-07-02

### Added

- add the beeper-phrase converter: notation in, audition WAV + phrase asm out (the audio lane's first tool, opened by `decisions/demand-gate-beeper-phrases.md`; calibrated by regenerating Gloaming's hand-authored phrase constants exactly)
- add `--repeat`: loop-point audition for title-screen phrases

### Fixed

- repair the Release-plz pipeline: the mediaspec path dependency now carries a version requirement (Asm198x's pattern), and this release was cut by hand to replace the v0.1.0 baseline tag, whose manifest release-plz could not package

## [0.1.0](https://github.com/build198x/build198x/releases/tag/build198x-v0.1.0) - 2026-06-11

### Added

- per-constraint dither defaults - Floyd-Steinberg for free-palette targets
- add Emu198x smoke-fixture generation
- add the build198x image CLI
- add the spec-driven image conversion pipeline
- add SCR, Koala, Art Studio, and ILBM codecs

### Fixed

- resolve residual review findings
- apply code-review safe fixes
- render previews PAR-corrected so they show display proportions

### Other

- deduplicate determinism-sensitive kernels and spec-key the CLI gates
- scaffold workspace per the project-skeleton standard
