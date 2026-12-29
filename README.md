# Build198x

The build-tools pipeline for the [198x family](https://github.com/build198x) — everything between authored source and a runnable artifact that isn't assembly or emulation.

One binary, one subcommand per tool:

```
build198x image  <input.png> --machine <id> --format <f>   # images → native screen formats
build198x tiles  --machine <id> --palettes <file> --screen <art.png> -o <dir> --name <name>
build198x beeper <input.bpr> [--repeat <n>]                # phrase notation → audition WAV + Spectrum beeper asm
build198x adf    create <out.adf> [flags]                  # files + directories → Amiga OFS/FFS volume
build198x adf    <program> -o <out.adf>                    # hunk executable → bootable Amiga disk
build198x basic  <in.bas> --machine <id> -o <out>          # numbered BASIC listing → tape or PRG
build198x basic  lint <in.bas>... --machine <id> [--fix]   # check (and mend) a listing against its listed form
build198x tape   --machine <id> --code <bin> --load-address <n> -o <out>  # a program, and any loader and loading screen, → one tape
build198x dfs    --code <bin> --load-address <n> | --basic <in.bas> -o <out.ssd>  # a program → a BBC Micro disc that starts it
build198x amsdos --code <bin> --load-address <n> | --basic <in.bas> -o <out.dsk>  # a program → an Amstrad CPC disc
build198x gemdos --program <prg> [--screen <picture>] -o <out.st>  # a program → an Atari ST disk that starts itself
build198x msxdos --code <bin> --load-address <n> | --basic <in.bas> -o <out.dsk>  # a program → an MSX disk that starts itself
build198x d64    --code <game.prg> | --basic <in.bas> -o <out.d64>  # a program → a C64 or VIC-20 disk
build198x crt    --code <game.prg> -o <out.crt>             # a program → a C64, VIC-20, MSX, Master System or Mega Drive cartridge
```

## The tools

**`image`** — converts modern images to native screen formats: Spectrum `.scr`, C64 Koala and Art Studio, Amiga IFF/ILBM. Spec-driven (the [`mediaspec198x`](crates/mediaspec198x) capability layer describes each machine's constraints; the pipeline searches within them), deterministic byte-for-byte across platforms for PNG input, and emitting a machine-readable JSON report. First consumer: Code198x curriculum art. `image lint` reports where an image breaks what the machine can show, without changing it: whole cells, colours per cell, see-through pixels (the Spectrum has none) and a sprite's mask. It shares its rules with the converter and with the browser build, `@build198x/web`, which Code198x's sprite course uses. `image sprite` encodes lint-clean art, or a sheet of frames, as the bytes a program draws: for the Spectrum, a bitmap, a mask and attributes, as binary files to `INCBIN`. Each machine's sprite profile in `mediaspec198x` sets the rules. Spectrum only for now. `image descale` reduces art that arrives enlarged, such as a 400% export from an editor, to one pixel per art pixel, keeping every colour exactly; the browser build has it too, as `descaleImage`.

For the Amiga, `--format planar` writes the raw bitplanes a program blits or points bitplane DMA at, plus `<stem>.pal.bin`: one `$0RGB` word per colour register, padded to `2^planes`. `--layout interleaved` stores one row of every plane in turn instead of each whole plane in turn. `--size native` keeps art at its own size, with no resampling, for both `planar` and `ilbm`: a strip of 8×8 glyphs, a logo, a playfield wider than the screen. The palette is sorted by red, green, blue, so black is colour 0 whenever the art uses it. With `--keep-palette`, an indexed PNG's own palette is used instead, in its order and with any unused entries, and each pixel keeps its index: for art whose colour registers a program changes, such as colour cycling or a copper that swaps a band's colours.

```
build198x image font.png --machine commodore-amiga-ocs --format planar --size native --dither none -o font.bin
```

**`tiles`** — converts PNGs into tiles, maps and palettes for NES NROM and Master System games. Repeated tiles are stored once. The report shows palette choices, tile budgets and the positions of refused pixels. See [NES tiles](#nes-tiles) for conversion, preview and decode, and [Master System tiles](#master-system-tiles) for what differs there.

**`beeper`** — turns a textual phrase notation (notes, durations, rests) into two renderings of one timing model: a square-wave WAV for fast audition by ear, and the phrase as ZX Spectrum assembly in the table-free `beep`/`rest` idiom the Code198x curriculum teaches. Calibrated by regenerating Gloaming's hand-authored phrase constants exactly. First consumer: Gloaming's audio pass. The tool emits phrases, never the playback routines — those stay hand-written curriculum content.

**`adf`** — creates, masters, verifies, and inspects Commodore Amiga ADF floppy images. `master` (and the shorthand form shown above) packages one hunk executable into a bootable disk; `--screen` adds an IFF ILBM picture that shows while the program loads. `create` authors a general OFS or FFS volume from files and directories. `verify` performs a deep structural and checksum check, while `info` reports the filesystem and directory contents. The command delegates the disk layout to the standalone [`format198x-commodore-amiga-adf`](https://crates.io/crates/format198x-commodore-amiga-adf) library owned by Format198x; Build198x owns the mastering workflow and CLI.

**`hdf`** — masters a 2 MiB Amiga hard disk with one mountable FFS data partition from host files and directories. The [HDF mastering guide](docs/amiga-hdf.md) has an example and the guest readback procedure.

**`dfs`** — masters a BBC Micro disc that starts a machine-code or BASIC program with SHIFT and BREAK. See [BBC Micro discs](#bbc-micro-discs).

**`amsdos`** — masters an Amstrad CPC disc whose machine-code or BASIC program `RUN"DISC` starts. See [Amstrad CPC discs](#amstrad-cpc-discs).

**`gemdos`** — masters an Atari ST disk that starts a program when the machine is turned on. See [Atari ST disks](#atari-st-disks).

**`msxdos`** — masters an MSX disk that starts a machine-code or BASIC program when the machine is turned on. See [MSX disks](#msx-disks).

**`plus3`** — masters a Spectrum +3 disk whose machine-code program the **Loader** menu option starts, with an optional loading screen. See [Standard Spectrum +3 disks](#standard-spectrum-3-disks).

**`d64`** — masters a C64 or VIC-20 disk whose machine-code or BASIC program `LOAD"*",8` and `RUN` start. See [C64 disks](#c64-disks) and [VIC-20 media](#vic-20-media).

**`crt`** — masters a plain 8K or 16K C64 cartridge whose machine-code program starts at power-on, an 8K VIC-20 one, an MSX one, which can hold BASIC instead, a Master System one of up to 512K, or a Mega Drive one of up to 4 MB. See [C64 cartridges](#c64-cartridges), [VIC-20 media](#vic-20-media), [MSX cartridges](#msx-cartridges) and [Master System cartridges](#master-system-cartridges).

**`basic`** — turns a numbered BASIC listing into the file its machine loads: a self-starting ZX Spectrum `.tap`, a Commodore 64 or VIC-20 `.prg` or `.tap` tape, a BBC Micro `.uef` tape, an Amstrad CPC `.cdt` tape, or an MSX `.cas` or `.wav` tape. `basic lint` checks (and, with `--fix`, mends) a listing against the *listed form* — see [BASIC listings](#basic-listings) below. First consumer: Code198x's ~170 BASIC lesson pages, which had a listing but nothing to run.

**`tape`** — masters a program onto a tape for the named machine. On the ZX Spectrum (`--machine sinclair-zx-spectrum`) that is a `.tap` of an auto-running BASIC loader, a SCREEN$ and the CODE, the commercial cassette shape of 1983–84. The loader is generated, so the tool can check that the CODE fits the model, that the entry lies inside it, and that it sits high enough for the loader to `CLEAR` and `LOAD` beneath it. `--basic` uses your own loader instead, and `--screen` your own art (a built-in test card stands in until there is some). On the Spectrum, a program that is only itself on tape is Asm198x's to frame; the moment a second artifact joins it, the tape is mastered here. First consumer: Meteor Storm's tape, which `build198x tape --basic` reproduces byte for byte.

For a 128K program, `--model 128k` lets `--bank` fill the extra memory banks. Repeat it for each bank, and add `@` and an address if the file doesn't load at 49152:

```sh
build198x tape --machine sinclair-zx-spectrum --model 128k --code game.bin --load-address 32768 \
  --bank 1=music.bin --bank 3=levels.bin@50000 -o game.tap
```

The banks are 0, 1, 3, 4, 6 and 7. Banks 2 and 5 are always in view, so their bytes go in `--code`, and so can bank 0's. The program starts with bank 0 in view and paging still on. If bank 7's file goes past 56063, the end of the second screen, the program starts with interrupts off. On a +2A or +3 the ROM's interrupt routine lowers the byte at 58880 (`$E600`) in that bank whenever it isn't zero, so use your own interrupt routine or leave that byte alone. A tape that fills all 128K takes about 13 minutes.

On the Amstrad CPC (`--machine amstrad-cpc`) it writes a `.cdt` of one machine-code file, in the format the CPC's own firmware saves, so `RUN"` loads and starts it (on a 664 or 6128, type `|TAPE` first):

```sh
build198x tape --machine amstrad-cpc --code game.bin --load-address 16384 -o game.cdt
```

The program must lie within 64–45311, the RAM the firmware frees for it. `--entry` starts it somewhere other than its first byte, and `--speed 2000` halves the time the data takes to load. First consumer: Code198x's Naptime.

`--screen` adds a loading screen, and a BASIC loader that shows it. `RUN"` still starts the tape:

```sh
build198x tape --machine amstrad-cpc --code game.bin --load-address 16384 \
  --screen title.bin --screen-mode 1 --palette 0,26,6,24 --border 0 -o game.cdt
```

The picture is 16,384 bytes of the CPC's own screen memory, for mode 0, 1 or 2. `--palette` gives a colour from 0 to 26 for each of the mode's inks, numbered as in BASIC, and `--border` sets the border's. The picture takes no memory from the program, and stays up until it starts. The firmware then clears the screen and resets the mode and colours. At 1000 baud the picture adds about three and a half minutes of tape, and at 2000 just under two.

On the MSX (`--machine microsoft-msx1`) it writes a `.cas` or `.wav` of one machine-code file. See [MSX tapes](#msx-tapes).

On the C64 (`--machine commodore-c64`) it writes a `.tap`, in the format the C64's own ROM saves. Hold SHIFT and press RUN/STOP to load and start it:

```sh
build198x tape --machine commodore-c64 --code game.prg -o game.tap
build198x tape --machine commodore-c64 --code game.bin --load-address 49152 -o game.tap
```

A `.prg` holds its own load address, and any other file needs `--load-address`. The program must lie within 2049–40959 (`$0801`–`$9FFF`) or 49152–53247 (`$C000`–`$CFFF`). It can't load at 40960–49151, because the C64 checks a tape by reading the program back, and reads its BASIC ROM there. If the program loads at 2049 and starts with its own BASIC line, that starts it. Any other program gets a small loader, as on a [C64 disk](#c64-disks). There is no loading screen, because the C64 blanks the picture while it reads a tape. A tape loads slowly: 8 KB takes about three minutes. For a BASIC listing, use [`build198x basic`](#basic-listings).

On the BBC Micro (`--machine acorn-bbc-micro`) it writes a `.uef` of one machine-code file, as the machine's own `*SAVE` records it. `*RUN GAME` loads and starts it, and so does `*RUN ""`:

```sh
build198x tape --machine acorn-bbc-micro --code game.bin --load-address 6400 --name GAME -o game.uef
```

The program must lie within 3584–31743 (`&0E00`–`&7BFF`), between the system's workspace and the MODE 7 screen. If the machine has a disc filing system, type `*TAPE` first. A program that finishes should go back to BASIC with `*BASIC`: after `*RUN` from tape, returning with `RTS` leaves BASIC reporting an error, even for a file the BBC saved itself. For a BASIC listing, use [`build198x basic`](#basic-listings).

`--screen` adds a loading screen, and a BASIC loader that shows it. Start that tape with `CHAIN ""`:

```sh
build198x tape --machine acorn-bbc-micro --code game.bin --load-address 6400 --name GAME \
  --screen title.bin --screen-mode 5 --palette 0,4,6,7 -o game.uef
```

The picture is the mode's own screen memory: 20,480 bytes in modes 0 to 2, 10,240 in modes 4 and 5, and 1,000 in MODE 7. `--palette` gives a colour from 0 to 15 for each of the mode's colours. The program must then fit below the screen, which leaves about 8.5 KB in modes 0 to 2 and 18.5 KB in modes 4 and 5. A bigger picture also takes longer: at 1200 baud, 20 KB is about four and a half minutes of tape.

Each tool opened on a named concrete need (the demand gate): see [`decisions/demand-gate-opening.md`](decisions/demand-gate-opening.md), [`decisions/demand-gate-beeper-phrases.md`](decisions/demand-gate-beeper-phrases.md), [`decisions/demand-gate-adf-master.md`](decisions/demand-gate-adf-master.md), [`decisions/demand-gate-basic.md`](decisions/demand-gate-basic.md), [`decisions/demand-gate-tape-master.md`](decisions/demand-gate-tape-master.md), [`decisions/demand-gate-nes-tiles.md`](decisions/demand-gate-nes-tiles.md), and [`decisions/demand-gate-master-system-tiles.md`](decisions/demand-gate-master-system-tiles.md).

## Install

Every route below installs the full `build198x`. The ADF-only tool follows.

**macOS or Linux, with Homebrew** (Apple Silicon Macs, ARM64 or x86-64
Linux):

```sh
brew install build198x/tap/build198x
```

**macOS or Linux, without Homebrew.** The installer puts `build198x` in
`~/.cargo/bin` (or `$CARGO_HOME/bin`) and adds that folder to your `PATH`:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/build198x/build198x/releases/latest/download/build198x-installer.sh | sh
```

**Windows (x64).** In PowerShell. The installer puts `build198x.exe` in
`%USERPROFILE%\.cargo\bin` and adds that folder to your `PATH`, so open a new
terminal afterwards:

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/build198x/build198x/releases/latest/download/build198x-installer.ps1 | iex"
```

**By hand.** The [latest release](https://github.com/build198x/build198x/releases/latest)
has one archive per system, each with a `.sha256` file to check it against:

| System | Archive |
|---|---|
| Windows, x64 | `build198x-x86_64-pc-windows-msvc.zip` |
| macOS, Apple Silicon | `build198x-aarch64-apple-darwin.tar.xz` |
| Linux, x86-64 | `build198x-x86_64-unknown-linux-gnu.tar.xz` |
| Linux, ARM64 | `build198x-aarch64-unknown-linux-gnu.tar.xz` |

Unpack it and move `build198x` (`build198x.exe` on Windows) into a folder on
your `PATH`. The macOS binaries are signed with a Developer ID and notarised by
Apple. Run a downloaded binary from Terminal: macOS won't open a downloaded
command-line binary from Finder, however it is signed.

**Intel Macs.** [0.10.1](https://github.com/build198x/build198x/releases/tag/build198x-v0.10.1)
is the last version with an Intel Mac package. You can still build newer
versions from source, but we don't test them on Intel.

Check it works with `build198x --version`.

### The ADF-only tool

`build198x-adf` is the `adf` command on its own, for when Amiga disks are all
you need. Install it with Homebrew or from crates.io:

```sh
brew install build198x/tap/build198x-adf
cargo install build198x-adf
```

[Its releases](https://github.com/build198x/build198x/releases?q=build198x-adf)
carry the same kinds of archives and installers as the full tool's.

Its verbs mirror `build198x adf`, without `--screen` and with `manifest` for canonical provenance JSON and `mutate` for corruption fixtures:

```sh
build198x-adf mygame -o mygame.adf
build198x-adf mygame -o mygame.adf --protect e --force   # replace it, execute-only
build198x-adf create data.adf --label Data --add readme.txt --mkdir docs
build198x-adf create game.adf --add mygame=c/mygame --protect-file c/mygame=e
build198x-adf verify data.adf
build198x-adf info --recursive data.adf
build198x-adf manifest data.adf
```

## NES tiles

Available since [Build198x 0.8.3](https://github.com/build198x/build198x/releases/tag/build198x-v0.8.3).
Start with a 256×240 PNG drawn in NES colours. Save the palettes you used
as hardware colour numbers in a text file, for example `art.palettes`.

```text
bg0 $21 $0F $31 $30
bg1 $21 $07 $17 $2A
bg2 $21 $07 $17 $27
bg3 $21 $0F $1A $2A
sp0 $21 $0F $16 $37
sp1 $21 $0F $16 $30
sp2 $21 $0F $27 $38
sp3 $21 $0F $10 $30
```

Each palette starts with the same backdrop. Draw with the exact RGB values
from the pinned [`emu198x-v1` palette](crates/mediaspec198x/src/nintendo_nes.rs).
Every 16×16 background region must fit one declared `bg` palette. An opaque
sprite pixel uses one of the last three colours of a declared `sp` palette.
Use fully transparent pixels for everything else in a sprite cell.

```sh
build198x tiles --machine nintendo-nes --palettes art.palettes \
    --screen title.png --screen game.png -o build --name art --preview preview.png
```

You can pass each input flag more than once. One invocation shares the tile
budgets across every input.

| Input | Layout |
| --- | --- |
| `--screen title.png` | One 256×240 picture. |
| `--font font.png:ABC` | One 8×8 cell per character in reading order. Font tiles are allocated before the other background tiles. |
| `--blocks terrain.png` | A grid of 16×16 blocks by default. Use `--block-size 32x32` or another positive multiple of 16 in each dimension to group records. |
| `--sprites runner.png` | A grid of 8×8 cells. Set `--sprite-size 8x16` to use tall sprites for the whole project. |

The example writes `art.chr` (256 background tiles and 256 sprite tiles),
`art.pal` (palette RAM), `title.nam` and `game.nam` (nametables with attributes),
`art.inc` (glyph, block and tile-count symbols), and `report.json`. A block
sheet also writes a `.blk` file with five bytes per 16×16 record. Its logical
blocks and the records within each block are both in reading order. Sprite
placements in the report include the bank-local tile number, palette and
flip flags. [See the layout details and NES sprite placement example](docs/plans/2026-12-01-nes-tiles.md#using-nes-sprite-cells).

`--preview` writes a PNG from the converted bytes. It shows the first screen,
or the first block sheet or sprite sheet when there are no screens. A
font-only project previews the background tile bank. Add `--watch` to
rebuild after an image or palette edit. A refused edit preserves the last
successful files and prints the diagnostic to stderr. Use `--force` to
replace existing files on the first build. Stop watching with Ctrl+C.

Reopen converted data in a pixel editor with `tiles decode`.

```sh
build198x tiles decode --machine nintendo-nes --chr build/art.chr \
    --palettes build/art.pal --screen build/title.nam -o decoded
```

This writes `decoded/title.png` and a reusable `decoded/palettes.txt`. For
blocks, use `--blocks build/terrain.blk` and pass its logical dimensions
with `--block-size` and its number of blocks across with `--block-columns`.
The defaults are 16×16 and one column. With just CHR and palette RAM, decode
writes `background.png` and `sprites.png` as 16-column tile sheets coloured
with `bg0` and `sp0`.

## Master System tiles

The command works as it does for the [NES](#nes-tiles), with these differences.

Screens are 256×192. Declare two palettes of sixteen colours as colour RAM
bytes, `%00BBGGRR`. A background tile can use either palette, and sprites
always use `bg1`. Draw with red, green and blue at 0, 85, 170 or 255.

```text
bg0 $10 $00 $25 $15 $01 $01 $14 $00 $15 $00 $01 $11 $0A $20 $11 $25
bg1 $39 $00 $3F $2B $03 $02 $09 $04 $2A $15 $06 $1B $1F $34 $27 $3A
```

```sh
build198x tiles --machine sega-master-system --palettes art.palettes \
    --screen stage.png --front stage-front.png --recolour bg0:stage-dim.png \
    --blocks heads.png --block-size 16x16 \
    --sprites ghost.png --sprite-size 8x16 -o build --name art
```

A tile that is another one flipped is stored once. Two masks can follow a
`--screen`. Each is the size of the screen, with whole 8×8 tiles white where
marked and black or transparent elsewhere.

- **`--front`** marks tiles that stand in front of sprites. Colour 0 of a
  marked tile still stays behind them.
- **`--recolour bg0:mask.png`** marks tiles drawn in the other palette's
  colours but shown in `bg0`. Use it when a program changes a tile's palette
  while it runs, such as a scene that is dark until a light reaches it.

| File | Contents |
| --- | --- |
| `art.chr` | Every tile, to copy to the start of video RAM. It stops after the last one used. |
| `stage.nam` | The 32×24 screen map, two bytes a tile, to copy to `$3800`. |
| `heads.blk` | Map entries for each block in turn. Blocks can be any multiple of 8×8, which is also the default. |
| `art.pal` | 32 bytes of colour RAM. |
| `art.inc` | `equ` symbols for glyphs, blocks, sprites and sizes. `TILE_BYTES` is the length of `art.chr`. |

Backgrounds and sprites share 448 tiles, and all the sprites must be in the
same half of video RAM. They follow the background if everything fits in the
first 256 tiles. Otherwise they start at tile 256, where at most 192 fit.
`SPRITE_TILE_BANK` says which half: write `$FB` to register 6 for 0 or `$FF`
for 1. `SPRITE_GHOST_0` is the number to put in the sprite table for the first
cell of `ghost.png`, `SPRITE_GHOST_1` the next, and so on.

`tiles decode` writes the tiles as one sheet, `tiles.png`, when given no maps.
For blocks that aren't 16×16, give `--block-size` as you did when converting.

## BASIC listings

```sh
build198x basic hello.bas --machine sinclair-zx-spectrum -o hello.tap
build198x basic hello.bas --machine commodore-c64 -o hello.prg
build198x basic hello.bas --machine commodore-c64 -o hello.tap
build198x basic hello.bas --machine acorn-bbc-micro -o hello.uef
build198x basic hello.bas --machine amstrad-cpc -o hello.cdt
build198x basic hello.bas --machine microsoft-msx1 -o hello.cas
build198x basic lint hello.bas --machine sinclair-zx-spectrum --fix
```

`--machine` picks the machine (`sinclair-zx-spectrum`, `commodore-c64`,
`commodore-vic-20`, `acorn-bbc-micro`, `amstrad-cpc` or `microsoft-msx1`); the
BASIC dialect and the output container follow from it — a `.tap` (ROM header
plus data block, auto-running from the program's first line) for the
Spectrum, a `.prg` at `$0801` or a `.tap` tape for the C64, the same for the VIC-20 at
the address its [RAM](#vic-20-media) sets, a `.uef` tape for the BBC Micro
(BASIC II on a Model B), a `.cdt` tape for the Amstrad CPC, a `.cas` or `.wav`
tape for the MSX. An existing output is replaced
only with `--force`; a Makefile rule can start with `rm -f $@` instead.

A BBC Micro tape holds the same file BASIC's own `SAVE` would write. It can't
start itself: load and run it with `CHAIN ""`. `--name` sets the name on a
Spectrum or BBC Micro tape. The BBC Micro can't find a name with a space in
it, so spaces become `_`.

For the C64, the output's extension picks a `.prg` or a tape. The tape holds the
file `SAVE"NAME"` would write, and SHIFT with RUN/STOP loads and runs it. Its
name is made of capitals, digits, spaces, full stops and hyphens, and any other
character becomes a hyphen.

An Amstrad CPC tape holds the file `SAVE"name"` would write. Type `RUN"` and
press a key to load and run it. `--ascii` writes the plain text
`SAVE"name",A` would instead, which loads the same way. The machine then reads
each line as if it were typed. `--dialect` picks the BASIC: `1.0`, the default, is the
CPC464's and runs on every model; `1.1` adds the keywords of the 664 and 6128,
such as `FRAME` and `FILL`. BASIC 1.0 takes those words for variables, so build
a program that uses them with `--dialect 1.1`.

An MSX tape holds the file `CSAVE"name"` would write. Type `CLOAD` to load it,
then `RUN`. With `--ascii` it holds the text `SAVE"CAS:name"` would write, which
`RUN"CAS:"` loads and starts in one go. Names are up to six characters. The
output's extension picks a `.cas` image for emulators or a `.wav` to
[play into a real machine](#msx-tapes). Strings and remarks can use the
characters on MSXs sold in most of Europe, such as `£`, `é` and `♥`; Japanese,
Korean and Brazilian machines show others in their place.

**The listed form.** A source file is written exactly as the machine's own
`LIST` command would display it, line by line. That is the binding rule (see
Code198x `docs/specifications/unit.md`): the reader sees the same program on
the page and in the emulator, and it also pins down every space and blank
line, which is what the lint rules below check. On the Spectrum, for example,
a space typed around `=` is stored and `LIST` prints it, so it costs a byte
and shows on screen; the house style types none there, and the
`stored-space` rule flags one. `LIST` also prints a space after `CHR$`
before its argument, so the listed form has one:

```
before: 10 LET n = n + 1
after:    10 LET n=n+1

before: PRINT CHR$(147)
after:  PRINT CHR$ (147)
```

`build198x basic` runs every lint rule before it writes anything, so a
Makefile cannot build a listing that fails lint. `build198x basic lint`
reports each finding as `file:line:column: rule: message`:

| Rule | Machine | Catches |
|---|---|---|
| `listing-form` | all | a line that differs from its listed form (including a blank line — `LIST` never shows one); `--fix` rewrites it |
| `stored-space` | Spectrum | a space outside strings and `REM` that the ROM stores and lists, such as `LET n = n + 1`; `--fix` removes it. A space inside a numeric variable name (`my score`), which the ROM allows and ignores, is left alone |
| `string-var-name` | Spectrum | string variables longer than one letter (`name$`), which the ROM rejects |
| `keyword-var-name` | Spectrum | a variable named like a keyword (`ink`), which the tokeniser can turn into a token |
| `statement-keyword` | Spectrum | a statement that does not start with a command keyword, such as C64-style `GOTO 10` or `x=1` (the Spectrum needs `GO TO` and `LET`). The ROM's editor refuses the line and a tape built from it stops with C Nonsense in BASIC. A statement starts at the start of the line, after a `:` outside strings and `REM`, and after `THEN`; an empty statement (`::`, a trailing `:`) is fine |
| `keyword-in-name` | C64, VIC-20 | a keyword with name letters on both sides (`SCORE` holds `OR`), which BASIC V2 turns into a token, so it is not one variable. One-sided contact (`FORI`, `PRINTA`) is ordinary unspaced BASIC V2 and is not flagged |
| `var-name-clash` | C64, VIC-20 | variables that share their first two characters and type (`SCORE`, `SCALE`), which BASIC V2 treats as one |
| `proc-name-gap` | BBC Micro | a space between `PROC` or `FN` and its name (`PROC train`). BASIC II reports `Bad call`, or stores a definition that can't be found |
| `line-order` | all | duplicate or descending line numbers |

`lint --fix` rewrites each listing to its listed form in place — mending
`listing-form` and `stored-space`, and dropping any blank line — then reports
what remains (a rule like `string-var-name` names a real syntax problem, not
a formatting one, so `--fix` leaves it for you to fix by hand). A line with a
`statement-keyword` finding is left exactly as written, since its listed
form would be refused too. `listing-form` and `stored-space` are not
reported on that line, because `--fix` will not apply them there; any other
finding on it still is. A file
already in listed form is left untouched, so a Makefile can run `lint --fix`
on every build without rewriting files that don't need it.

Where a tool and a machine's ROM disagree, **the ROM is the authority.** The
C64 tokeniser, for instance, stores `?` as the `PRINT` token the way the real
machine does; VICE's `petcat` does not, and build198x's corpus test
(`crates/build198x/tests/basic_corpus.rs`) documents that kind of divergence
explicitly rather than treating petcat as the reference.

## Standard Spectrum +3 disks

```sh
build198x plus3 --code game.bin --load-address 32768 -o game.dsk
build198x plus3 --code game.bin --load-address 32768 --screen title.scr -o game.dsk
```

This makes a disk that starts the program on a Spectrum +3. Put it in drive A,
switch on and choose **Loader** from the menu.

The tool writes the BASIC loader. It sets the colours, shows the loading screen
if you give one, loads the program and calls `--entry`, or the program's first
byte. The screen is a 6,912-byte `.scr`, which `build198x image` makes. The
program must fit between the loader and the top of memory: 24016-65535 always
does, if it uses no extra memory banks.

`--bank` fills the +3's extra memory banks, as it does on a 128K tape:

```sh
build198x plus3 --code game.bin --load-address 32768 \
  --bank 1=music.bin --bank 3=levels.bin@50000 -o game.dsk
```

The banks are 0, 1, 3, 4, 6 and 7, and the program starts with bank 0 in view
and paging still on. Filling bank 1 erases the RAM disk. Bank 7 is special,
because the +3's disk system keeps its own data there, past the second screen.
If bank 7's file goes past 56063, then:

- the program starts with interrupts off, and can't use the disk system
- the ROM's interrupt routine lowers the byte at 58880 (`$E600`) in bank 7
  whenever it isn't zero, so use your own or leave that byte alone

You can fill banks 0 and 7 at the same addresses. Bank 7's file is then the last
on the disk, has no +3DOS header, and is read straight from the disk controller.
If a sector can't be read, the border turns red and the loader keeps trying.

`--basic` puts your own listing on the disk instead:

```sh
build198x plus3 --basic loader.bas --code game.bin --load-address 32768 -o game.dsk
```

The program's file is then called `DIAG.BIN`. Your listing must load that name
and call the right address, because the tool neither checks nor rewrites it.

The disk is the +3's standard format: one side, 40 tracks and 180 KiB, in a
standard `.dsk` file. Existing output needs `--force`, and invalid input leaves it
alone. Other sizes, EDSK files and editing an existing disk aren't supported.

## BBC Micro discs

```sh
build198x dfs --code game.bin --load-address 6400 --name GAME -o game.ssd
build198x dfs --basic game.bas --title "MY GAME" -o game.ssd
```

This masters an Acorn DFS disc that starts its program: hold SHIFT, press BREAK,
then let go of SHIFT. `--code` takes an assembled program, and `--basic` a
numbered listing, which must pass the lint rules above.

`--screen`, `--screen-mode` and `--palette` add a loading screen to a
machine-code program, as they do for a [BBC Micro tape](#the-tools).

The disc system uses the memory below `&1900`, so a program must load at 6400 or
above and end by 31743, or below its loading screen. A machine-code program may
return to BASIC with `RTS`.

The image is one side of 80 tracks, or 40 with `--tracks 40`. The program's name
is up to 7 characters and the title up to 12.

## Amstrad CPC discs

```sh
build198x amsdos --code game.bin --load-address 16384 -o game.dsk
build198x amsdos --basic game.bas -o game.dsk
```

This masters a disc for a CPC664, a CPC6128, or a CPC464 with a disc drive. The
CPC doesn't start discs by itself: the player types `RUN"DISC`. `--name GAME`
makes that `RUN"GAME`.

`--code` takes an assembled program. `--screen`, `--screen-mode`, `--palette`
and `--border` add a loading screen to it, as they do for a
[CPC tape](#the-tools). The disc system keeps its own data from `&A700` up, so a
program must lie within 64–42751. That is about 2.5 KB less than a tape allows.
The picture takes none of it.

`--basic` takes a numbered listing, which must pass the lint rules above.
`--dialect` and `--ascii` mean what they do for `build198x basic`.

The image is one side of 40 tracks in the CPC's data format, with 178 KB for
files.

## MSX tapes

```sh
build198x tape --machine microsoft-msx1 --code game.bin --load-address 36864 -o game.cas
build198x tape --machine microsoft-msx1 --code game.bin --load-address 36864 -o game.wav
```

This writes one machine-code file, as the MSX's own `BSAVE` does. Type
`BLOAD"CAS:",R` to load and start it. A `.cas` is for emulators. A `.wav` is the
sound itself, to play into a real machine or record on a cassette. Keep it as a
`.wav`: shrinking it to an MP3 can damage the waves the machine listens for.

The program must lie within 32768–61439 (`$8000`–`$EFFF`), and from 49152
(`$C000`) if it is to run on a machine with 16 KB. A disc system takes memory
from the top of that, so end by 56063 (`$DAFF`) if the machine has one. `--entry` starts
the program somewhere other than its first byte.

`--screen` adds a loading screen, and a BASIC loader that shows it. Start that
tape with `RUN"CAS:"`:

```sh
build198x tape --machine microsoft-msx1 --code game.bin --load-address 36864 \
  --screen title.sc2 --border 1 -o game.wav
```

The picture is for SCREEN 2: the `.sc2` file MSX drawing programs save, the same
video memory without its header, or 6,144 bytes of shapes then 6,144 of colours.
Sprites in it aren't shown. `--border` sets the border's colour, from 0 to 15. The
shapes appear first, then the colours, and the picture stays up until the program
changes it. It takes no memory from the program, and adds about two and a half minutes
of tape at 1200 baud.

A `.wav` runs at 1200 baud, which every MSX and tape deck can read: 8 KB takes
about a minute and a half. `--speed 2400` halves that, but not every deck can
keep up.

## Atari ST disks

```sh
asm198x --dialect vasm --tos game.s -o game.prg
build198x gemdos --program game.prg -o game.st
```

Put the disk in, turn the ST on, and the program starts. It goes in the disk's
`AUTO` folder, whose programs TOS runs before the desktop. A program that uses
GEM's windows and menus can't start from there.

`--program` takes a standard ST program (`.prg` or `.tos`), which TOS can load at
any address. A game written for one fixed address can start with a few
instructions that copy it there.

`--screen` shows a picture while the program loads. It takes a DEGAS (`.pi1`,
`.pi2`, `.pc1`, `.pc2`) or NEOchrome (`.neo`) file, in low or medium resolution.
The program starts in the picture's resolution, with its colours. A monochrome
monitor skips the picture.

The image is one side of 80 tracks: 360 KB, which every ST drive reads.
`--sides 2` makes a 720 KB disk for a double-sided drive.

## MSX disks

```sh
build198x msxdos --code game.bin --load-address 36864 -o game.dsk
build198x msxdos --basic game.bas -o game.dsk
```

Put the disk in, turn the MSX on, and the program starts. `--code` takes an
assembled program, and `--basic` a numbered listing, which must pass the lint
rules above. `--ascii` stores the listing as plain text.

`--screen` and `--border` add a loading screen to a machine-code program, as they
do for an [MSX tape](#msx-tapes).

The disk system takes memory from the top, so a program must lie within
32768–56063 (`$8000`–`$DAFF`). That is about 5 KB less than a tape allows. The
picture takes none of it.

The image is one side of 80 tracks: 360 KB, which every 3.5-inch MSX drive reads.
`--sides 2` makes a 720 KB disk for a double-sided drive.

## MSX cartridges

```sh
build198x crt --machine microsoft-msx1 --code game.bin --load-address 16448 -o game.rom
build198x crt --machine microsoft-msx1 --basic game.bas -o game.rom
```

This makes a cartridge that starts when the MSX is turned on, as a `.rom` for an
emulator or an EPROM.

With `--code`, the program runs from the cartridge's ROM, so assemble it to lie
within 16448–49151 (`$4040`–`$BFFF`) and keep its variables in RAM, from 49152
(`$C000`) up. The cartridge is 16K if the program ends by 32767 (`$7FFF`), and
otherwise 32K. The tool adds a header, and a start-up that switches in the second
half of a 32K one. A program that loads at 16384 (`$4000`) with its own `AB`
header is used as it is.

With `--basic`, the MSX runs the listing from the cartridge. It can be up to
16,367 bytes once stored, and sits in the second half of a 32K cartridge. Some
machines leave their start-up message on the screen, so begin with `CLS` or
`SCREEN`.

## C64 disks

```sh
build198x d64 --code game.prg -o game.d64
build198x d64 --code game.bin --load-address 49152 -o game.d64
build198x d64 --basic game.bas --screen title.koa -o game.d64
```

This masters a 1541 disk. The player types `LOAD"*",8` and then `RUN`.

`--code` takes an assembled program. A `.prg` holds its own load address, and any
other file needs `--load-address`. If the program loads at 2049 (`$0801`) and
starts with its own BASIC line, `RUN` starts it directly. Any other program gets
a small loader, which starts it at `--entry` or at its first byte.

`--basic` takes a numbered listing, which must pass the lint rules above.

`--screen` shows a picture while either kind loads. It takes the Koala Painter
or Art Studio file that `build198x image` makes, and `--border` sets the border's
colour. The screen goes back to normal before the program starts.

A program must lie within 2049–53247 (`$0801`–`$CFFF`), or end by 52223
(`$CBFF`) with a loading screen. It can load beneath the BASIC ROM
(40960–49151), but can't start there.

## Master System cartridges

```sh
build198x crt --machine sega-master-system --code game.bin -o game.sms
```

This makes a `.sms` for an emulator, a flash cartridge or an EPROM. The console
starts a program at address 0, so assemble yours from there. The file is padded
to 32K, 64K, 128K, 256K or 512K. Past 48K, your program has to switch banks
itself.

Consoles sold outside Japan have a start-up ROM. The ones tested look for a header
at 32752 (`$7FF0`) and won't start a cartridge without a right one. The tool writes
it, so leave those 16 bytes blank, all `$00` or all `$FF`. To set a product code
or version, put your own `TMR SEGA` header there, and the tool fills in the
checksum, region and size.

The header has passed three of the consoles' own start-up ROMs in an emulator.
It hasn't been tried on a real console yet.

## Mega Drive cartridges

```sh
build198x crt --machine sega-mega-drive --code game.bin -o game.md
```

This makes a ROM for an emulator, a flash cartridge or an EPROM. The output can be
a `.md` or a `.bin`, whichever you prefer. The program is the ROM from address 0,
up to 4 MB, and starts with the 68000's vectors.

Put Sega's 256-byte header at `$100`, starting with `SEGA MEGA DRIVE` or
`SEGA GENESIS`, with your title and other details. Without one, later consoles
won't start the game. The tool pads the ROM with `$FF` to 128K, 256K, 512K, 1 MB,
2 MB or 4 MB. Then it fills in where the ROM starts and ends, and the checksum.
It doesn't check the rest of the header.

If your game has a Z80 program too, assemble it first and include it in the 68000
one. `asm198x share` gives the 68000 the Z80's labels at the right addresses.

The header has passed the American console's own start-up ROM in MAME. It hasn't
been tried on a real console yet.

## C64 cartridges

```sh
build198x crt --code game.prg -o game.crt
build198x crt --code game.bin --load-address 32800 -o game.crt
```

This makes a plain cartridge that starts when the C64 is switched on: 8K if the
program ends by 40959 (`$9FFF`), and otherwise 16K. The program runs from the
cartridge's ROM, so assemble it to lie within 32800–49151 (`$8020`–`$BFFF`) and
keep its variables in RAM. In a 16K cartridge the ROM takes BASIC's place.

The tool adds a header, and a start-up that sets the machine up as the C64 does
for itself. The program then starts at `--entry`, or at its first byte. A program
that loads at 32768 (`$8000`) with its own `CBM80` header is used as it is.

Both sizes start in Emu198x, and the file is laid out the way VICE's loader
expects, though it hasn't been run in VICE. MAME 0.289 starts the 8K size but
not the 16K one, because it expects a 16K file to hold two 8K halves.

## VIC-20 media

```sh
build198x tape --machine commodore-vic-20 --code game.prg -o game.tap
build198x d64 --machine commodore-vic-20 --code game.prg -o game.d64
build198x crt --machine commodore-vic-20 --code game.bin --load-address 40992 -o game.crt
build198x basic game.bas --machine commodore-vic-20 --ram 8k -o game.tap
build198x d64 --machine commodore-vic-20 --basic game.bas -o game.d64
```

These work as they do for the C64. SHIFT and RUN/STOP load and start a tape,
`LOAD"*",8` and `RUN` start a disk, and a cartridge starts when the VIC-20 is
switched on. There is no loading screen.

**Tapes and disks work only with the RAM they were made for**, because adding RAM
moves where BASIC programs start. `--ram` says how much is added:

| `--ram` | BASIC starts at | The program must end by |
|---|---|---|
| `none` (the default) | 4097 (`$1001`) | 7679 (`$1DFF`) |
| `3k` | 1025 (`$0401`) | 7679 (`$1DFF`) |
| `8k` | 4609 (`$1201`) | 16383 (`$3FFF`) |
| `16k` | 4609 (`$1201`) | 24575 (`$5FFF`) |
| `24k` | 4609 (`$1201`) | 32767 (`$7FFF`) |

**A cartridge is 8K**, and its program runs from the ROM. Assemble it to lie
within 40992–49151 (`$A020`–`$BFFF`), or give a program that loads at 40960
(`$A000`) with its own `A0CBM` header, which is used as it is. An output named
`.crt` suits VICE and Emu198x. One named `.a0` or `.rom` is the ROM alone, for
MAME or an EPROM.

## Trying them on a real machine

The tapes, disks and cartridges above have been checked in emulators, not yet on
real hardware. If you have a working Spectrum, CPC, C64, VIC-20 or BBC
Micro, please
[try our tests](https://build198x.github.io/hardware/). They check themselves and
show PASS or FAIL.

## Exit codes

Every command, in `build198x` and `build198x-adf` alike, exits with the same
code for the same kind of failure, so a script can act on the code alone.
`build198x --help` prints the table.

| Code | Meaning |
|---|---|
| 0 | Success. |
| 1 | A check ran and said no: `verify` found damage, `basic lint` found listings unlike what LIST shows, or `image lint` found an image the machine can't show. |
| 2 | Usage or argument error. |
| 3 | An input is missing, unreadable or in the wrong format (including a corrupt disk, or BASIC that won't build). |
| 4 | The input is valid, but the output can't be built from it: the disk is full, the CODE runs past RAM, the path isn't on the disk. |
| 5 | The output exists and `--force` wasn't given, or it can't be written. |
| 6 | Some inputs of a batch succeeded and some failed (`image`). |

## The roster and the gate

Three bands: **asset conversion** (graphics, audio, palettes), **data packing** (crunchers, level/tilemap packers), and **media mastering** (disk and tape images, bootable media — ADF, D64, TAP, and friends). It meets [Asm198x](https://github.com/asm198x) at the program-framing handoff: Asm198x emits the program, Build198x masters it onto media.

The wider roster stays demand-gated: each tool starts when its own concrete need fires, never speculatively. A **membership test** keeps the scope honest — a tool belongs here only if it *converts, packs, or masters build inputs into machine-ready data or media*, or [exports existing media to another format](decisions/play198x-boundary.md). Assembly is Asm198x; emulation is Emu198x; cataloguing is Cat198x; playback of existing media is Play198x.

## Two rules, inherited from Asm198x

**Native output only, never a bespoke format.** And every tool is validated against reality: format encoders round-trip against reference tools and golden fixtures ([`decisions/validation-tiers.md`](decisions/validation-tiers.md)), contracted conversions are byte-identical across platforms ([`decisions/determinism-contract.md`](decisions/determinism-contract.md)), and the beeper's timing model is proven against hand-authored constants from shipped game code.

Build198x is the build-tools sibling of the 198x family, alongside Code198x, Emu198x, Asm198x, Cat198x, Forge198x, and Play198x.
