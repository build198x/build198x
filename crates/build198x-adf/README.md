# build198x-adf

A small command-line tool to **read and write Commodore Amiga `.adf` floppy disk
images**: master a hunk executable into a bootable disk, build arbitrary volumes,
verify a disk's integrity, and inspect its contents.

It's a thin front-end over the [`format198x-commodore-amiga-adf`] library:
deterministic, dependency-light, OFS and FFS.

## Install

With Homebrew on macOS or Linux:

```sh
brew install build198x/tap/build198x-adf
```

Supports ARM64 and x86-64 Linux, and macOS on Apple Silicon.
[0.10.1](https://github.com/build198x/build198x/releases/tag/build198x-adf-v0.10.1)
is the last version with an Intel Mac package. You can still build newer
versions from source, but we don't test them on Intel.

The macOS binaries on the [Releases page](https://github.com/build198x/build198x/releases)
are signed with a Developer ID and notarised by Apple. Run a downloaded binary
from Terminal: macOS won't open a downloaded command-line binary from Finder,
however it is signed.

Or build from source:

```sh
cargo install build198x-adf
```

## Use

```sh
# master a hunk executable into a bootable disk (OFS boots on a bare A500/KS1.3):
build198x-adf mygame -o mygame.adf
build198x-adf mygame -o mygame.adf --force       # replace the disk the line above made
build198x-adf mygame -o locked.adf --protect e   # execute-only, matching `protect +e`
build198x-adf mygame -o mygame-ffs.adf --ffs      # FFS: denser, needs Kickstart 2.0+
build198x-adf mygame -o mygame-hd.adf --hd       # 1760K high-density disk; needs an HD drive

# build an arbitrary volume — files, directories, bootable or not:
build198x-adf create data.adf --label Data --add readme.txt --add logo.iff=art/logo.iff --mkdir docs
build198x-adf create game.adf --add mygame=c/mygame --startup mygame   # bootable
build198x-adf create game.adf --add mygame=c/mygame --protect-file c/mygame=e

# check integrity (exit 0 sound, 1 corrupt) and inspect contents:
build198x-adf verify mygame.adf
build198x-adf info mygame.adf
build198x-adf info --recursive mygame.adf  # complete tree, with full paths
build198x-adf manifest mygame.adf > mygame.manifest.json

# copy one file out (names match as AmigaDOS matches them, ignoring case):
build198x-adf extract mygame.adf s/startup-sequence -o startup.txt
```

Output is human-readable by default. Pass `--format json` on any verb for a
single machine-readable line. `master` and `create` write disks atomically,
and replace an existing disk only when given `--force`. An input is never
replaced, even with `--force`.

## Verbs

- **`master <exe> -o <out.adf>`** — one hunk executable → a bootable disk that
  runs straight into your program (a generated `s/startup-sequence`). The bare
  `build198x-adf <exe> -o <out.adf>` is shorthand for this.
- **`create <out.adf>`** — assemble a volume from `--add host[=dest]` files and
  `--mkdir` directories; `--bootable` / `--startup <cmd>` for a boot disk.
- **Protection bits** — `master --protect <rwed>` sets the program permissions;
  `create --protect-file <dest>=<rwed>` sets an added file's permissions. The
  default is `rwed`; `e` matches the AmigaDOS command `protect <file> +e`.
- **Density** — `master` and `create` write an 880K DD floppy unless `--hd`
  asks for a 1760K high-density one, which only an HD drive can read.
- **`verify <disk.adf>`** — deep checksum + structure check.
- **`info <disk.adf>`** — label, filesystem, and root listing; add
  `--recursive` for a deterministic complete-tree listing.
- **`extract <disk.adf> <amiga-path> -o <host-path>`** — copy one file's exact
  bytes out, reporting the spelling stored on the disk. The disk is only read;
  an existing host file is kept unless `--force` is given.
- **`manifest <disk.adf>`** — canonical, schema-versioned provenance JSON;
  `inspect` is an alias.

## Exit codes

Every verb uses the same codes as `build198x`, so a script can act on the code
alone. `build198x-adf --help` prints the table.

| Code | Meaning |
|---|---|
| 0 | Success. |
| 1 | A check ran and said no: `verify` found damage, `basic lint` found listings unlike what LIST shows, or `image lint` found an image the machine can't show. |
| 2 | Usage or argument error. |
| 3 | An input is missing, unreadable or in the wrong format (including a corrupt disk, or BASIC that won't build). |
| 4 | The input is valid, but the output can't be built from it: the disk is full, the CODE runs past RAM, the path isn't on the disk. |
| 5 | The output exists and `--force` wasn't given, or it can't be written. |
| 6 | Some inputs of a batch succeeded and some failed (`image`). |

## Corruption fixtures

```sh
build198x-adf mutate mygame.adf boot-checksum -o bad-boot.adf --format json
build198x-adf mutate mygame.adf bitmap-free --path c/run -o bad-bitmap.adf
```

`mutate` writes a copy of a disk with one named structure damaged, for testing
tools that should reject it.

| Mutation | Damage | `verify` reports |
|---|---|---|
| `boot-checksum` | boot block checksum | boot checksum |
| `root-checksum` | root block checksum | root checksum |
| `bitmap-checksum` | bitmap block checksum | bitmap checksum |
| `bitmap-free --path P` | P's header block marked free in the bitmap | filesystem structure |
| `header-checksum --path P` | P's header block checksum | header checksum |
| `hash-chain-loop --path P` | P's hash-chain link points back at P | directory cycle |
| `hash-chain-range --path P` | P's hash-chain link points past the end of the disk | block pointer out of range |
| `data-checksum --path P` | checksum of P's first OFS data block | OFS data-block checksum |
| `data-owner --path P` | P's first data block names the root as its owner | filesystem structure |
| `data-sequence --path P` | P's first data block's sequence number off by one | filesystem structure |
| `data-next --path P` | P's first data block's next-block link cut | filesystem structure |
| `extension-checksum --path P` | checksum of P's last extension block | extension-block checksum |
| `extension-loop --path P` | P's last extension block links to itself | extension chain loop |
| `extension-range --path P` | P's last extension block links past the end of the disk | block pointer out of range |

A `*-checksum` mutation flips the low bit of that checksum and keeps every
other byte. The other mutations change one field and repair the checksum of
each block they touch, so only the structural check fails; `check` names the
exact problem.

The source must pass `verify`. Before writing, the tool confirms the result
fails `verify` with the reason above and `check` with only the intended
problem. The hash-chain mutations need P to be the last entry in its chain,
because changing a non-zero link would also lose the entries after it. The
`data-*` mutations need an OFS disk (FFS data blocks have no header) and a
file with data; `data-next` needs at least two data blocks. The `extension-*`
mutations need a file with an extension block (more than 72 data blocks). An
existing destination is replaced only with `--force`, and the source never
is.

The receipt reports both SHA-256 hashes, the Amiga path (`null` in JSON for
whole-volume mutations), the affected block, the zero-based byte offset in
the image, the old and new big-endian 32-bit values of the changed field, and
whether a checksum was repaired.

Use these deliberately malformed images as targeted regression fixtures.
Keep fuzzing to explore failures outside the named cases.

## Provenance schema

`build198x.adf.provenance.v1` is a byte-stable inspection contract. It records
the disk SHA-256 and geometry, DOS and boot/root/bitmap metadata, the complete
tree, path-resolution evidence, file pointer and OFS chain evidence, logical
byte ranges, and the library's allocation/ownership verification report. It
never records a host path, timestamp, or other ambient state.

Compatible additions require a new schema identifier when they change stable
field meaning or ordering. Arrays remain in AmigaDOS name order or their
defined on-disk traversal order. Consumers must reject unknown schema IDs
rather than silently applying v1 semantics.

## Notes

- **OFS boots on any Kickstart** (including 1.3); **FFS needs 2.0+** — the 1.3
  ROM's floppy filesystem is OFS-only.
- **Deterministic** — the same inputs always produce identical bytes.
- Assembling a hunk executable is a separate step (any Amiga assembler, e.g.
  `vasm -Fhunkexe`); this tool takes the executable and writes the disk.

## Part of the 198x family

`build198x-adf` is the standalone twin of the `build198x adf` subcommand in
[Build198x], the 198x family's build-tools pipeline. The disk-format logic lives
in [`format198x-commodore-amiga-adf`]; install this if you just want the ADF tool
without the rest of the pipeline.

## Licence

GPL-2.0-or-later.

[`format198x-commodore-amiga-adf`]: https://crates.io/crates/format198x-commodore-amiga-adf
[Build198x]: https://github.com/build198x/build198x
