#!/usr/bin/env python3
"""Convert the pinned Dash art board and compare frozen NES frames in Emu198x."""

import argparse
import json
from pathlib import Path
import runpy
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
BOARD_COMMIT = "3bea06dc39d86fda2a364b160b409d3ffadc58e4"
BOARD_PATH = "platforms/nintendo-entertainment-system/games/dash/art-board/generate.py"
WIDTH, HEIGHT = 256, 240
TRANSPARENT = b"\0\0\0\0"


def run(*args, cwd, data=None):
    result = subprocess.run(
        args, cwd=cwd, input=data, stdout=subprocess.PIPE, stderr=subprocess.PIPE
    )
    if result.returncode:
        command = " ".join(map(str, args))
        raise RuntimeError(
            f"{command} in {cwd} exited {result.returncode}\n"
            f"{result.stdout.decode(errors='replace')}{result.stderr.decode(errors='replace')}"
        )
    return result.stdout


def load_board(repo, out):
    source = out / "generate.py"
    source.write_bytes(run("git", "show", f"{BOARD_COMMIT}:{BOARD_PATH}", cwd=repo))
    old_argv, sys.argv = sys.argv, [str(source), str(out / "original.asm")]
    try:
        return runpy.run_path(str(source))
    finally:
        sys.argv = old_argv


def png(tool, path, rows):
    pixels = b"".join(pixel for row in rows for pixel in row)
    run(tool, "write", str(len(rows[0])), str(len(rows)), path, cwd=path.parent, data=pixels)


def background(canvas, palettes):
    return [
        [palettes[canvas.attr[y // 16][x // 16]][pixel] for x, pixel in enumerate(row)]
        for y, row in enumerate(canvas.px)
    ]


def sprite_pixels(pattern, palette):
    return [
        [palette[index] if index else TRANSPARENT for index in row]
        for row in pattern
    ]


def sprite_sheet(patterns):
    # Fit every input cell on one strip. A cell key is a source pattern and
    # its palette, as the art board may use a pattern under several palettes.
    return [[pixel for cell in patterns.values() for pixel in cell[y]] for y in range(8)]


def expected_frame(rows, draws, patterns):
    frame = [row.copy() for row in rows]
    # Lower OAM indices take priority when opaque sprite pixels overlap.
    for top, tile, palette, left in reversed(draws):
        for y, row in enumerate(patterns[tile, palette], start=top + 1):
            for x, pixel in enumerate(row, start=left):
                if pixel != TRANSPARENT and 0 <= x < WIDTH and 0 <= y < HEIGHT:
                    frame[y][x] = pixel
    return frame


def sprite_oam(draws, cells):
    data = bytearray()
    for top, tile, palette, left in draws:
        cell = cells[tile, palette]
        attr = cell["palette"] | cell["flip_horizontal"] << 6 | cell["flip_vertical"] << 7
        data.extend((top & 0xFF, cell["tile"], attr, left))
    return data.ljust(256, b"\xff")


def palette_file(path, codes):
    lines = []
    for start, prefix in [(0, "bg"), (16, "sp")]:
        for slot in range(4):
            index = start + slot * 4
            lines.append(f"{prefix}{slot} " + " ".join(f"${code:02X}" for code in codes[index:index + 4]))
    path.write_text("\n".join(lines) + "\n", encoding="ascii")


def build_project(args, board, path, level, palette_rgb, keys):
    path.mkdir()
    codes = board["palette_bytes"](board["LEVELS"][level])
    palette_file(path / "dash.palettes", codes)
    colours = [palette_rgb[index] for index in codes]
    palettes = [colours[i:i + 4] for i in range(0, len(colours), 4)]
    patterns = {
        (tile, palette): sprite_pixels(board["sprite_tiles"][tile], palettes[4 + palette])
        for tile, palette in keys
    }
    sprites = path / "sprites.png"
    png(args.png, sprites, sprite_sheet(patterns))
    glyphs = "".join(board["FONT"])
    font = [
        [palettes[0][pixel] for ch in glyphs for pixel in board["glyph_tile"](ch)[y]]
        for y in range(8)
    ]
    png(args.png, path / "font.png", font)
    images = {}
    screens = ["title", "game"] if level == 0 else ["game"]
    for screen in screens:
        for step in range(board["BG_FRAMES"]):
            name = f"{screen}-{step}"
            rows = background(board[f"build_{screen}"](step), palettes)
            images[name] = rows
            png(args.png, path / f"{name}.png", rows)
    screen_flags = [flag for name in images for flag in ("--screen", f"{name}.png")]
    run(
        args.build, "tiles", "--machine", "nintendo-nes", "--palettes", "dash.palettes",
        "--font", f"font.png:{glyphs}", "--sprites", sprites, *screen_flags,
        "--name", "art", "-o", "native", cwd=path,
    )
    native = path / "native"
    report = json.loads((native / "report.json").read_text(encoding="utf-8"))
    if level == 0 and report["background_tiles"] != 251:
        raise RuntimeError(f"shared title and game bank used {report['background_tiles']} tiles, expected 251")
    sprite_report = report["sprites"]
    if sprite_report["pattern_bank"] != 1 or sprite_report["tiles_used"] != 49:
        raise RuntimeError(f"unexpected Dash sprite bank or tile count in {native / 'report.json'}")
    cells = dict(zip(keys, sprite_report["sheets"][0]["cells"], strict=True))
    return images, patterns, native, cells


def capture(args, path, native, map_name, expected, oam):
    path.mkdir()
    for source, target in [
        ("art.chr", "art.chr"), ("art.pal", "art.pal"), (f"{map_name}.nam", "screen.nam"),
    ]:
        shutil.copyfile(native / source, path / target)
    (path / "sprites.oam").write_bytes(oam)
    png(args.png, path / "expected.png", expected)
    shutil.copyfile(HERE / "viewer.s", path / "viewer.s")
    # Assemble in the frame directory so .incbin reads that frame's native files.
    run(args.asm, "--dialect", "ca65", "-C", HERE / "viewer.cfg", "viewer.s", "-o", "viewer.nes", cwd=path)
    run(args.emu, "--rom", "viewer.nes", "--frames", "8", "--screenshot", "capture.png", cwd=path)
    run(args.png, "compare", "expected.png", "capture.png", cwd=path)


def executable(parser, name):
    tool = shutil.which(name)
    if tool is None:
        parser.error(f"cannot find executable {name}")
    return Path(tool).resolve()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--code198x-docs", type=Path, required=True, help="checkout containing the pinned art board commit")
    parser.add_argument("--out", type=Path, required=True, help="new directory for PNGs, reports and ROMs")
    parser.add_argument("--build", default="build198x")
    parser.add_argument("--png", default="dash_acceptance_png")
    parser.add_argument("--asm", default="asm198x")
    parser.add_argument("--emu", default="emu198x-nes")
    args = parser.parse_args()
    for name in ("build", "png", "asm", "emu"):
        setattr(args, name, executable(parser, getattr(args, name)))
    out = args.out.resolve()
    out.mkdir(parents=True)
    board = load_board(args.code198x_docs.resolve(), out)
    rgb = run(args.png, "palette", cwd=out)
    palette_rgb = [rgb[i:i + 3] + b"\xff" for i in range(0, len(rgb), 3)]
    scenes = [("title", 0), *(("game", level) for level in range(len(board["LEVELS"])))]
    draws = {
        (screen, level): [board["sprite_step"](step, screen, level) for step in range(board["STEPS"])]
        for screen, level in scenes
    }
    keys = list(dict.fromkeys(
        (tile, palette) for frames in draws.values() for frame in frames for _, tile, palette, _ in frame
    ))
    total = 0
    for level, (name, *_) in enumerate(board["LEVELS"]):
        path = out / name
        images, patterns, native, cells = build_project(args, board, path, level, palette_rgb, keys)
        for screen, screen_level in scenes:
            if screen_level != level:
                continue
            for step, placements in enumerate(draws[screen, level]):
                map_name = f"{screen}-{step % board['BG_FRAMES']}"
                expected = expected_frame(images[map_name], placements, patterns)
                capture(args, path / f"{screen}-step-{step:02}", native, map_name, expected, sprite_oam(placements, cells))
                total += 1
            print(f"{name} {screen}: {len(draws[screen, level])} frames matched", flush=True)
    print(f"{total} frames matched pixel for pixel. Assets and captures are in {out}.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError) as error:
        raise SystemExit(f"Dash tile acceptance: {error}") from None
