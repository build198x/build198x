# Amiga raw planar output for `build198x image`

Approved by Steve on 2026-12-05, with the interleaved layout and `--size native`
added at his request. Need: the WMAG intro's scroller font and logo
(see `decisions/demand-gate-amiga-planar.md`).

## What it does

`build198x image <art.png> --machine commodore-amiga-ocs --format planar
[--layout planes|interleaved] [--size screen|native] [--mode <m>] -o <name>.bin`

- Runs the same pipeline as `--format ilbm`: quantise and dither are
  unchanged.
- `--size screen` (the default) fits the art to the mode's screen, as today.
  `--size native` keeps the art at its own size with no resampling: a strip of
  glyphs, a logo, a playfield wider than the screen. It applies to `ilbm`
  and `planar`; an ILBM that isn't screen-sized is a valid brush. Rows pad to
  a word boundary with colour 0.
- `<name>.bin`: the bitplanes as bitplane DMA and the blitter read them. Each
  row is `row_bytes(width)` bytes (word-aligned), MSB = leftmost pixel.
  - `planes` (default): plane 0, then plane 1, and so on, each a whole plane.
  - `interleaved`: for each row, that row of plane 0, then of plane 1, and so on.
- `<name>.pal.bin`: one big-endian `$0RGB` word per colour register, COLOR00
  first, padded with `$0000` to `2^planes` entries, so a program can copy a
  fixed count.
- The planes come from the ILBM codec itself: encode uncompressed, then
  `decode_planar`. No new bit-packing code.

## Steps

1. **Bump `format198x-commodore-amiga-ilbm` to 0.1.3** (adds `decode_planar`).
   *Verify:* `cargo test --workspace` green.
2. **Decision record** `decisions/demand-gate-amiga-planar.md`.
3. **`--size native`** in the pipeline (`Options::size`, skipping
   `letterbox`; refused for cell-constrained modes) and the CLI flag for
   `ilbm` and `planar`.
   *Verify:* a native-size conversion keeps the input's dimensions; screen
   size output is byte-identical to before (existing goldens unchanged).
4. **`--format planar` and `--layout`** in `crates/build198x/src/main.rs`:
   `Format::Planar`, the layout flag (usage error unless `--format planar`),
   the palette output included in the alias and no-clobber checks, help
   text, README.
   *Verify:* tests below; `cargo clippy --workspace --all-targets -- -D warnings`;
   `cargo fmt --all --check`.
5. **Tests** `crates/build198x/tests/image_planar_cli.rs`:
   - planes output equals `decode_planar` of the same input's ILBM output
     (two paths, one answer);
   - interleaved output is the same rows reordered;
   - the palette words equal the ILBM CMAP at 4 bits per gun, padded to
     `2^planes`;
   - `--layout` without `--format planar` exits 2; `--size` with a
     Spectrum or C64 format exits 2;
   - `--size native` keeps a 304×8 input at 304×8 (38 bytes a row);
   - an existing `.pal.bin` without `--force` exits 5 and writes nothing.
6. **Use it** in the WMAG intro (font sheet), from the branch build.
7. **PR** with a `feat:` title; release follows the usual release-plz batch.
