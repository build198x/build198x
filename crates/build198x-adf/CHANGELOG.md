# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.11.0](https://github.com/build198x/build198x/compare/build198x-adf-v0.10.1...build198x-adf-v0.11.0) - 2026-12-23

### Added

- [**breaking**] stop building packages for Intel Macs

## [0.10.1](https://github.com/build198x/build198x/compare/build198x-adf-v0.10.0...build198x-adf-v0.10.1) - 2026-12-23

### Fixed

- open 82-cylinder Amiga disk images

## [0.5.1](https://github.com/build198x/build198x/compare/build198x-adf-v0.5.0...build198x-adf-v0.5.1) - 2026-12-08

### Fixed

- *(adf)* retain isolated fixture checks with ADF 0.3.8

## [0.4.1](https://github.com/build198x/build198x/compare/build198x-adf-v0.4.0...build198x-adf-v0.4.1) - 2026-12-03

### Added

- report where an image breaks what the machine can show

## [0.4.0](https://github.com/build198x/build198x/compare/build198x-adf-v0.3.3...build198x-adf-v0.4.0) - 2026-12-01

### Changed

- **Breaking:** every verb now exits with the same code for the same kind of
  failure, matching `build198x`, so a script can act on the code alone.
  `build198x-adf --help` prints the table:

  | Code | Meaning |
  |---|---|
  | 0 | success |
  | 1 | a check ran and said no: `verify` found damage, or `basic lint` found listings unlike LIST |
  | 2 | usage or argument error |
  | 3 | an input is missing, unreadable or in the wrong format |
  | 4 | the input is valid, but the output can't be built from it |
  | 5 | the output exists (without `--force`) or can't be written |
  | 6 | some inputs of a batch succeeded and some failed (`image`) |

  These codes moved, all from 1:
  - a missing input or a corrupt disk exits 3;
  - a full disk, a path that isn't on the disk, or a `mutate` fixture that
    can't be made from the disk you gave exits 4;
  - an output that exists, can't be written or names one of the inputs
    exits 5;
  - a name AmigaDOS refuses exits 2.

  `verify` still exits 1 for a damaged disk. ([#114](https://github.com/build198x/build198x/issues/114))

### Added

- `mutate --force` replaces an existing output. Without it, `mutate` refuses
  with exit 5 and names `--force`. It never replaces the source disk, even
  with `--force`. ([#114](https://github.com/build198x/build198x/issues/114))

## [0.3.3](https://github.com/build198x/build198x/compare/build198x-adf-v0.3.2...build198x-adf-v0.3.3) - 2026-12-01

### Added

- The first release with signed macOS binaries. They are signed with a
  Developer ID and notarised by Apple. Run a downloaded binary from Terminal:
  macOS won't open a downloaded command-line binary from Finder, however it
  is signed. 0.3.1 and 0.3.2 were meant to ship them, but neither release
  published any binaries. The tool behaves exactly as in 0.3.0. ([#116](https://github.com/build198x/build198x/issues/116))

## [0.3.2](https://github.com/build198x/build198x/compare/build198x-adf-v0.3.1...build198x-adf-v0.3.2) - 2026-11-30

### Added

- The first release with signed macOS binaries. They are signed with a
  Developer ID and notarised by Apple. 0.3.1 was meant to ship them, but its
  release stopped before publishing any binaries. The tool behaves exactly as
  in 0.3.0. ([#116](https://github.com/build198x/build198x/issues/116))

No binaries were published for 0.3.2 either: the binaries were built, signed
and checked, but GitHub refused the final publishing step. The signed binaries
ship with 0.3.3.

## [0.3.1](https://github.com/build198x/build198x/compare/build198x-adf-v0.3.0...build198x-adf-v0.3.1) - 2026-11-30

### Added

- The macOS binaries are signed with a Developer ID and notarised by Apple.
  Apple can't attach its approval to a bare command-line binary, so macOS
  checks it online the first time the binary runs. Homebrew and installer
  users were never blocked and notice no change.
  ([#116](https://github.com/build198x/build198x/issues/116))

No binaries were published for 0.3.1: a release check failed on Windows and
stopped the release before anything shipped. The source crate is on crates.io
as usual. The signed binaries ship with 0.3.3.

## [0.3.0](https://github.com/build198x/build198x/compare/build198x-adf-v0.2.18...build198x-adf-v0.3.0) - 2026-11-30

### Changed

- **Breaking:** `master` and `create` no longer replace an existing disk on their own.
  Building over one now needs `--force`; without it the command exits 5 and
  leaves the disk untouched, as `image` and `tape` already did. An input is
  never replaced, even with `--force`.

  To keep rebuilding in place, delete the old disk first (a Makefile rule can
  start with `rm -f $@`), or pass `--force`. Older releases reject `--force`
  as an unknown flag, so `rm -f` is the choice for files shared across
  versions. ([#113](https://github.com/build198x/build198x/issues/113))

## [0.2.18](https://github.com/build198x/build198x/compare/build198x-adf-v0.2.17...build198x-adf-v0.2.18) - 2026-11-30

### Fixed

- `master` and `create` no longer replace their own input. Before,
  `build198x-adf master game -o game` turned the executable into a disk, and
  `create notes.txt --add notes.txt` did the same to the added file, both
  exiting 0. Giving an input's path as the output, by any spelling or through
  a symlink, is now refused with exit 1 and nothing is written.
  ([#107](https://github.com/build198x/build198x/issues/107))

## [0.2.17](https://github.com/build198x/build198x/compare/build198x-adf-v0.2.16...build198x-adf-v0.2.17) - 2026-11-30

### Added

- `mutate` can now damage every structure an ADF verifier checks, not just the
  boot and root checksums. New mutations, most selected with `--path`:
  `bitmap-checksum`, `bitmap-free`, `header-checksum`, `hash-chain-loop`,
  `hash-chain-range`, `data-checksum`, `data-owner`, `data-sequence`,
  `data-next`, `extension-checksum`, `extension-loop` and `extension-range`.
  A `*-checksum` mutation breaks only that checksum. The others change one
  field and repair the checksum, so only the structural check fails. See the
  README for what each one does and what `verify` reports.
  ([#101](https://github.com/build198x/build198x/pull/101),
  [#102](https://github.com/build198x/build198x/pull/102),
  [#103](https://github.com/build198x/build198x/pull/103),
  [#104](https://github.com/build198x/build198x/pull/104))
- `build198x-adf --version` (or `-V`) prints the tool's version.
  ([#99](https://github.com/build198x/build198x/pull/99))

### Changed

- Every mutation, including `boot-checksum` and `root-checksum`, must now fail
  `check` with exactly the intended problem before it is written. A fault that
  spills into another part of the disk is refused.

## [0.2.16](https://github.com/build198x/build198x/compare/build198x-adf-v0.2.15...build198x-adf-v0.2.16) - 2026-11-30

### Added

- `mutate <disk.adf> boot-checksum|root-checksum -o <out.adf>` writes a disk
  with one named checksum broken, for testing tools that should reject it. The
  source must pass `verify`, the output must be a new path, and the result is
  checked to fail at exactly that checksum before it is written. The receipt
  (`--format json` for one line) gives the block, byte offset, old and new
  checksum values, and the SHA-256 of both disks.
  ([#97](https://github.com/build198x/build198x/pull/97))

## [0.2.14](https://github.com/build198x/build198x/compare/build198x-adf-v0.2.13...build198x-adf-v0.2.14) - 2026-11-07

### Added

- `extract <disk.adf> <amiga-path> -o <host-path>` copies one file's exact
  bytes out of an ADF. Names match the way AmigaDOS matches them, ignoring
  case, and the report gives the spelling stored on the disk. The disk is only
  read; an existing host file is kept unless `--force` is given.
  ([#91](https://github.com/build198x/build198x/pull/91))
- `--hd` writes a 1760K high-density disk from `master` and `create`, for
  content that doesn't fit the 880K DD default. Only an HD drive reads one.
  ([#89](https://github.com/build198x/build198x/pull/89))

### Changed

- Built on format198x-commodore-amiga-adf 0.3.5, which `manifest` now names
  as the library that read the disk, and on sha2 0.11.

## [0.2.13](https://github.com/build198x/build198x/compare/build198x-adf-v0.2.12...build198x-adf-v0.2.13) - 2026-10-22

### Fixed

- Accept native AmigaDOS disks with data after the bitmap allocation map.
  Checks still reject damaged checksums, padding bits and block allocations.

## [0.2.12](https://github.com/build198x/build198x/compare/build198x-adf-v0.2.11...build198x-adf-v0.2.12) - 2026-10-16

### Changed

- Publish unsigned producer source-lock receipts beside native archives.
  Packaging requires the committed Cargo.lock to remain unchanged; native
  qualification checks source, lock, target, producer run and archive/executable
  identities before hosting. Receipts do not establish the compiled
  dependency/features graph or a signing identity. ADF mastering behaviour is
  unchanged.
  ([#66](https://github.com/build198x/build198x/pull/66))

## [0.2.10](https://github.com/build198x/build198x/compare/build198x-adf-v0.2.9...build198x-adf-v0.2.10) - 2026-10-07

### Added

- Install native ARM64 Linux packages through Homebrew, alongside the existing
  x86-64 Linux and macOS packages. Both Linux architectures install the generated
  formula and check useful output before the tap is updated.
  ([#57](https://github.com/build198x/build198x/pull/57))

## [0.2.7](https://github.com/build198x/build198x/compare/build198x-adf-v0.2.6...build198x-adf-v0.2.7) - 2026-09-26

### Added

- **Protection bits.** `--protect <rwed>` sets the mastered program's
  permissions and `create --protect-file <dest>=<rwed>` sets an added file's.
  The default is `rwed`; `e` matches the AmigaDOS command `protect <file> +e`.

## [0.2.6](https://github.com/build198x/build198x/compare/build198x-adf-v0.2.5...build198x-adf-v0.2.6) - 2026-08-28

### Added

- *(adf)* add recursive inspection and provenance manifests ([#42](https://github.com/build198x/build198x/pull/42))

## [0.2.5](https://github.com/build198x/build198x/compare/build198x-adf-v0.2.4...build198x-adf-v0.2.5) - 2026-08-28

### Added

- **Prebuilt binaries and a Homebrew formula — the first release to carry
  either.** Until now this crate rode the CLI's `build198x-vX.Y.Z` tag, and
  that tag names a package, so cargo-dist built that one package and dropped
  the rest of the workspace. Two releases shipped with no adf archives at all
  ([#34](https://github.com/build198x/build198x/issues/34)). It tags itself
  now ([#37](https://github.com/build198x/build198x/pull/37)):

  ```
  brew install build198x/homebrew-tap/build198x-adf
  ```

  Shell and PowerShell installers ship beside the archives, and
  `cargo install build198x-adf` works as it always has. The tool itself is
  unchanged — this release is how you get it, not what it does.

## [0.2.4](https://github.com/build198x/build198x/compare/build198x-adf-v0.2.3...build198x-adf-v0.2.4) - 2026-08-28

### Other

- **Version bump only.** The release that added installers and a Homebrew tap
  ([#31](https://github.com/build198x/build198x/pull/31)) built `build198x`
  alone: the `build198x-v0.2.4` tag names a package, so cargo-dist announced
  that package and nothing else in the workspace
  ([#34](https://github.com/build198x/build198x/issues/34)). This binary has no
  archives and no formula in that release.

  `cargo install build198x-adf` installs 0.2.4 as usual, and `build198x adf` —
  the taught path — is in the `build198x` archives and formula.

## [0.2.3](https://github.com/build198x/build198x/compare/build198x-adf-v0.2.2...build198x-adf-v0.2.3) - 2026-08-27

### Fixed

- **`verify` called ordinary data disks corrupt.** Any disk whose boot-checksum
  field is zero was reported as `corrupt ADF: boot checksum`. AmigaDOS `Format`
  leaves that field zero until `Install` writes a bootstrap, so a plain data
  disk — including every disk `xdftool` produces — failed. A formatted disk
  with no bootstrap now verifies, and a disk that *does* carry a bootstrap must
  still have the right checksum.
- **A disk could only be filled halfway.** `master` and `create` refused
  anything over about 432K on an 880K floppy, because blocks were allocated
  upward from the root block and the whole lower half of the disk was never
  used. A single file now reaches about 865K — 98% of the media rather than 49%.

Both come from `format198x-commodore-amiga-adf` 0.3.0
([#22](https://github.com/build198x/build198x/pull/22)). Output is unchanged
byte-for-byte: the same executable mastered through the old and new versions
produces an identical image.

### Other

- `mediaspec198x`, the media capability spec, is now published as its own crate
  rather than consumed from a git revision
  ([#17](https://github.com/build198x/build198x/pull/17)). No change to what
  this tool does.
- Tracks Rust 1.98.0 ([#21](https://github.com/build198x/build198x/pull/21)).

## [0.2.2](https://github.com/build198x/build198x/compare/build198x-adf-v0.2.1...build198x-adf-v0.2.2) - 2026-08-26

### Added

- *(adf)* add create verb to build198x-adf (general Volume builder)
- *(adf)* add verify and info verbs to build198x-adf
- add FFS support and fix a protection bug that broke KS2.0+ boots
- add the standalone build198x-adf binary

### Other

- follow the format crates to their org-prefixed names
- release v0.2.1 ([#7](https://github.com/build198x/build198x/pull/7))
- *(adf)* describe build198x-adf as the full read/write ADF tool
- build198x-adf description + doc header reflect FFS support
- make build198x-adf publish-ready for crates.io
- consume format-commodore-amiga-adf from crates.io, not the workspace

## [0.2.1](https://github.com/build198x/build198x/compare/build198x-adf-v0.2.0...build198x-adf-v0.2.1) - 2026-07-10

### Added

- *(adf)* add create verb to build198x-adf (general Volume builder)
- *(adf)* add verify and info verbs to build198x-adf
- add FFS support and fix a protection bug that broke KS2.0+ boots
- add the standalone build198x-adf binary

### Other

- *(adf)* describe build198x-adf as the full read/write ADF tool
- build198x-adf description + doc header reflect FFS support
- make build198x-adf publish-ready for crates.io
- consume format-commodore-amiga-adf from crates.io, not the workspace
