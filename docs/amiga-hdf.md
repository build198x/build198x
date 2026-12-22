# Master an Amiga FFS data disk

`build198x hdf create` writes a 2 MiB whole-drive image. It has 128 cylinders,
one head and 32 sectors per track, with 512-byte sectors. Its Rigid Disk Block
describes a single classic FFS (`DOS\1`) data partition called `DH1` that
automounts on a compatible Amiga. The disk does not boot. Format198x defines
the [disk and filesystem layout](https://github.com/format198x/format198x/blob/main/decisions/commodore-amiga-hdf.md).

The output path is positional. `--label` sets the AmigaDOS volume name.
Without it, the label is the output filename stem with its first letter
uppercased. Use `--add 'host=guest'` to specify the path on the disk.
With just `--add host`, the host basename goes at the root. A guest path ending
in `/` keeps that basename inside the named directory. A host directory is
copied recursively, including empty directories. Use `--mkdir` for an empty
directory with no host counterpart.

Guest names use 1 to 30 ASCII bytes per component and compare
case-insensitively. Specify files and directories in the order you want them
added. Within a host directory, entries are visited in name order, depth
first. The writer sets all timestamps to zero, so host modification times
have no effect on the image. Host inputs must be regular files or directories.
The destination must be outside any input directory.

Without `--force`, an existing output is refused. A new image is staged in
the destination directory and published with a hard link, so that filesystem
must support hard links for creation without `--force`. With `--force`, a
finished image replaces the destination by rename.

## Build the qualification image

This uses the same original files and guest paths as the Format198x fixture.
In an empty directory, run the following with the installed `build198x`
command on `PATH`.

```sh
python3 - <<'PY'
from pathlib import Path

Path("assets/nested").mkdir(parents=True)
Path("assets/nested/hello.txt").write_bytes(b"A deterministic Amiga HDF fixture.\n")
Path("assets/payload.bin").write_bytes(
    bytes((i * 73 + (i >> 8)) & 255 for i in range(40_001))
)
PY

build198x hdf create qualify.hdf --label QUALIFY \
  --add assets/nested=docs/nested \
  --add assets/payload.bin=docs/payload.bin \
  --mkdir empty
```

| File | SHA-256 |
| --- | --- |
| `qualify.hdf` | `a319dfca1f42b0ad8a0bb551ee8f41f68e370171fde11b7cc2f8ea0a7dadd9f5` |
| `docs/nested/hello.txt` | `e7bf8c14df160ab82b133e439573e15b956b363d5931886804014d3dfa8c9b19` |
| `docs/payload.bin` | `24a5ebf4813bd40067aaa5ad2ea5ccdc005dab3b00f47d6640672d7b82aa4bb8` |

## Inspect and extract independently

Use amitools 0.10.2. `rdbtool info` reports cylinders 1–127 for `DH1`, the
512-byte block size, the classic FFS type and automount. The exported partition
contains 4,064 blocks. `xdftool` can list it and recover both files.

```sh
pipx install 'amitools==0.10.2'
rdbtool -r qualify.hdf info
rdbtool -r qualify.hdf export DH1 partition.hdf
mkdir extracted
xdftool -r partition.hdf list \
  + read docs/nested/hello.txt extracted/hello.txt \
  + read docs/payload.bin extracted/payload.bin
cmp assets/nested/hello.txt extracted/hello.txt
cmp assets/payload.bin extracted/payload.bin
```

## Read the same image from AmigaOS

The qualification run used FS-UAE 3.2.35 with an Amiga 1200 (PAL), Kickstart
3.1 rev 40.68 for the A1200 and Workbench 3.1 rev 40.42 booted from DF0.
Attach the CLI-generated image as a secondary read-only disk on the A1200
internal IDE controller. Kickstart supplies the FFS handler. The disk's
RDB contains no filesystem header or bundled handler.

Use a licensed ROM and Workbench disk and map a writable host directory as
`Evidence`. See the [FS-UAE hard drive guide](https://fs-uae.net/docs/3/hard-drives/).

```ini
amiga_model = A1200
kickstart_file = /absolute/path/to/kickstart.rom
floppy_drive_0 = /absolute/path/to/workbench.adf
hard_drive_0 = /absolute/path/to/guest-output
hard_drive_0_label = Evidence
hard_drive_1 = /absolute/path/to/qualify.hdf
hard_drive_1_type = rdb
hard_drive_1_controller = ide0
hard_drive_1_read_only = 1
```

In the guest Shell, copy both files to the host-backed volume. The copies
should match the hashes above.

```text
C:Copy QUALIFY:docs/nested/hello.txt Evidence:hello.txt
C:Copy QUALIFY:docs/payload.bin Evidence:payload.bin
```
