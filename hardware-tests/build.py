#!/usr/bin/env python3
"""Builds the real-hardware test pack: tapes, disks and cartridges that check themselves.

    python3 hardware-tests/build.py [--damage] [output folder]

The output folder defaults to target/hardware-test-pack.

Needs `asm198x` and `build198x`; set ASM198X or BUILD198X to use another copy.
--damage changes one byte in each program, so that every test should say FAIL.
"""
import os
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
ASM = os.environ.get("ASM198X", "asm198x")
BUILD = os.environ.get("BUILD198X", "build198x")
CODE = 512  # room for the checking code; the pattern follows it

DAMAGE = "--damage" in sys.argv
OUT = Path(next((a for a in sys.argv[1:] if not a.startswith("-")), HERE.parent / "target" / "hardware-test-pack"))


def pattern(start, length, bank=0):
    """The bytes check-z80.asm and check-6502.asm expect at these addresses."""
    return bytes(
        ((a & 255 ^ a >> 8) + (a >> 8) + bank * 32) & 255 for a in range(start, start + length)
    )


def run(*command):
    done = subprocess.run([str(c) for c in command], capture_output=True, text=True)
    if done.returncode:
        sys.exit(f"{' '.join(map(str, command))}\n{done.stdout}{done.stderr}")


def assemble(work, dialect, load, source, room=CODE):
    asm, code = work / "test.asm", work / "test.bin"
    asm.write_text(source)
    run(ASM, "--dialect", dialect, asm, "-o", code)
    code = code.read_bytes()
    if len(code) > room:
        sys.exit(f"the checking code is {len(code)} bytes, over the {room} allowed")
    return code.ljust(room, b"\0")


def z80(work, machine, title, load, length, banks=(), extra="", room=CODE):
    """A program of `length` bytes at `load`. `banks` are (bank, address, length)."""
    areas = [(0, load + room, length - room), *banks]
    if banks and machine == "spectrum.asm":
        areas[0] = (2, *areas[0][1:])  # $8000-$bfff is always bank 2
    rows = "".join(f"        db {b}\n        dw {a},{n}\n" for b, a, n in areas)
    checker = (HERE / "check-z80.asm").read_text()
    if machine in ("msx.asm", "sms.asm"):  # keep these in RAM, so that a cartridge can use them
        checker = checker.replace("failed: db 0\nfirst:  dw 0\n", "")
    source = (
        f"        org {load}\n{(HERE / machine).read_text()}{checker}"
        f"title:  db '{title}',13,13,0\nareais: db '{'BANK' if banks else 'PART'} ',0\nareas:\n{rows}        db $ff\n{extra}"
    )
    code = assemble(work, "pasmonext", load, source, room)
    return code + damage(pattern(*areas[0][1:], areas[0][0]))


def mos6502(work, machine, title, load, length, extra=""):
    body = (HERE / "check-6502.asm").read_text()
    source = (
        f"        * = {load}\nFROM = {load + CODE}\nTO = {load + length}\n{extra}"
        f"{(HERE / machine).read_text()}{body}"
    ).replace("passed  !text", f'words   !text "{title}", 0\npassed  !text')
    code = assemble(work, "acme", load, source)
    return code + damage(pattern(load + CODE, length - CODE))


def damage(data):
    if DAMAGE:
        data = bytearray(data)
        data[len(data) // 2] ^= 1
    return bytes(data)


# The loading pictures are plain vertical bars, which show up a byte that is out
# of place or a colour that is wrong.
def spectrum_bars():
    return bytes(6144) + bytes((x // 4) << 3 for _ in range(24) for x in range(32))


def cpc_bars():  # MODE 1: four colours of 20 bytes each
    return bytes([0x00, 0xF0, 0x0F, 0xFF][o % 80 // 20] if o < 2000 else 0 for o in range(2048)) * 8


def msx_bars():  # SCREEN 2: sixteen colours, two characters each
    return b"\xf0" * 6144 + bytes((x // 8 % 32) // 2 * 17 for x in range(6144))


def bbc_mode5_bars():  # four colours of 10 characters each
    return bytes([0x00, 0x0F, 0xF0, 0xFF][o % 320 // 80] for o in range(10240))


def bbc_mode7_bars():  # each row is one teletext colour
    return b"".join(bytes([145 + y % 7]) + b"\xff" * 39 for y in range(25)).ljust(1024, b"\0")


def koala_bars():  # sixteen colours, 2.5 characters each
    cells = bytes((x * 2 // 5) << 4 for _ in range(25) for x in range(40))
    return b"\x00\x60" + b"\x55" * 8000 + cells + bytes(1000) + b"\x00"


# Sixteen colours of 20 pixels each, a digit from 0 to 7 for each of red, green and blue.
BARS = (0x000, 0x700, 0x070, 0x007, 0x770, 0x077, 0x707, 0x777,
        0x333, 0x400, 0x040, 0x004, 0x440, 0x044, 0x404, 0x555)


def st_bars():  # a DEGAS picture in low resolution
    line = b"".join(
        sum(((x + i) // 20 >> plane & 1) << 15 - i for i in range(16)).to_bytes(2, "big")
        for x in range(0, 320, 16) for plane in range(4)
    )
    return b"".join(c.to_bytes(2, "big") for c in (0, *BARS)) + line * 200


def amiga_bars():  # an IFF ILBM picture in low resolution, short enough for an NTSC Amiga
    def chunk(kind, data):
        return kind + len(data).to_bytes(4, "big") + data

    size = (320).to_bytes(2, "big") + (200).to_bytes(2, "big")
    header = size + bytes(4) + bytes([4, 0, 0, 0, 0, 0, 10, 11]) + size
    colours = bytes((c >> shift & 7) * 0x22 for c in BARS for shift in (8, 4, 0))
    line = b"".join(
        sum((x // 20 >> plane & 1) << 319 - x for x in range(320)).to_bytes(40, "big")
        for plane in range(4)
    )
    return chunk(b"FORM", b"ILBM" + chunk(b"BMHD", header) + chunk(b"CMAP", colours)
                 + chunk(b"CAMG", bytes(4)) + chunk(b"BODY", line * 200))


# The consoles have no lettering of their own, and the Amiga test draws its own screen. Each number is a row of five dots.
LETTERS = {
    " ": (0, 0, 0, 0, 0, 0, 0), "0": (14, 17, 19, 21, 25, 17, 14), "1": (4, 12, 4, 4, 4, 4, 14),
    "2": (14, 17, 1, 2, 4, 8, 31), "3": (31, 2, 4, 2, 1, 17, 14), "4": (2, 6, 10, 18, 31, 2, 2),
    "5": (31, 16, 30, 1, 1, 17, 14), "6": (6, 8, 16, 30, 17, 17, 14), "7": (31, 1, 2, 4, 8, 8, 8),
    "8": (14, 17, 17, 14, 17, 17, 14), "9": (14, 17, 17, 15, 1, 2, 12),
    "A": (14, 17, 17, 31, 17, 17, 17), "B": (30, 17, 17, 30, 17, 17, 30),
    "C": (14, 17, 16, 16, 16, 17, 14), "D": (28, 18, 17, 17, 17, 18, 28),
    "E": (31, 16, 16, 30, 16, 16, 31), "F": (31, 16, 16, 30, 16, 16, 16),
    "G": (14, 17, 16, 23, 17, 17, 15), "I": (14, 4, 4, 4, 4, 4, 14),
    "K": (17, 18, 20, 24, 20, 18, 17), "L": (16, 16, 16, 16, 16, 16, 31),
    "M": (17, 27, 21, 21, 17, 17, 17), "N": (17, 17, 25, 21, 19, 17, 17),
    "O": (14, 17, 17, 17, 17, 17, 14), "P": (30, 17, 17, 30, 16, 16, 16),
    "R": (30, 17, 17, 30, 20, 18, 17), "S": (15, 16, 16, 14, 1, 1, 30),
    "T": (31, 4, 4, 4, 4, 4, 4), "Y": (17, 17, 17, 10, 4, 4, 4),
}
# Only for the Mega Drive, so that the other consoles' files stay the same.
MEGA_DRIVE_LETTERS = {
    "H": (17, 17, 17, 31, 17, 17, 17), "U": (17, 17, 17, 17, 17, 17, 14),
    "V": (17, 17, 17, 17, 17, 10, 4), "Z": (31, 1, 2, 4, 8, 16, 31),
}
SMS_COLOURS = (
    (0, 63, 1, 2, 4, 8, 16, 32, 21, 42, 5, 10, 20, 40, 17, 34),
    (0, 63, 12, 3, 48, 15, 51, 60, 7, 11, 13, 14, 19, 35, 44, 56),
)


def sms_rgb(colour):
    return bytes((colour >> shift & 3) * 85 for shift in (0, 2, 4))


def png(path, width, height, pixel, rgb=sms_rgb):
    """Saves a picture. `pixel(x, y)` gives the machine's colour, or None for clear."""
    def chunk(kind, data):
        body = kind + data
        return len(data).to_bytes(4, "big") + body + zlib.crc32(body).to_bytes(4, "big")

    rows = bytearray()
    for y in range(height):
        rows.append(0)
        for x in range(width):
            c = pixel(x, y)
            rows += bytes(4) if c is None else rgb(c) + b"\xff"
    size = width.to_bytes(4, "big") + height.to_bytes(4, "big")
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", size + b"\x08\x06\0\0\0")
                     + chunk(b"IDAT", zlib.compress(bytes(rows))) + chunk(b"IEND", b""))


def sms_art(work):
    """The lettering, all 32 colours in two rows, and a ball half behind a white wall."""
    chars = "".join(LETTERS)
    wall = lambda x, y: 120 <= x < 136 and 120 <= y < 152
    png(work / "font.png", 8 * len(chars), 8, lambda x, y: 63
        if y < 7 and x % 8 < 5 and LETTERS[chars[x // 8]][y] >> 4 - x % 8 & 1 else 0)
    png(work / "screen.png", 256, 192, lambda x, y: 63 if wall(x, y)
        else SMS_COLOURS[(y - 160) // 8][x // 16] if 160 <= y < 176 else 0)
    png(work / "wall.png", 256, 192, lambda x, y: 63 if wall(x, y) else 0)
    png(work / "ball.png", 16, 16, lambda x, y: 15
        if (2 * x - 15) ** 2 + (2 * y - 15) ** 2 < 240 else None)
    (work / "sms.palettes").write_text(
        "".join(f"bg{n} {' '.join(map(str, p))}\n" for n, p in enumerate(SMS_COLOURS)))
    run(BUILD, "tiles", "--machine", "sega-master-system", "--palettes", work / "sms.palettes",
        "--font", f"{work / 'font.png'}:{chars}", "--screen", work / "screen.png",
        "--front", work / "wall.png", "--sprites", work / "ball.png", "--sprite-size", "8x16",
        "--force", "-o", work / "sms", "--name", "art")
    names = (work / "sms" / "art.inc").read_text()
    tile = {}
    for line in names.splitlines():
        name, _, value = line.partition(" equ ")
        tile[name] = value
    glyphs = [tile["GLYPH_" + (c.strip() or "SPACE")] if c in LETTERS else tile["GLYPH_SPACE"]
              for c in map(chr, range(32, 91))]
    data = lambda name, code: f"{name}: db " + "\n        db ".join(
        ",".join(map(str, code[i:i + 32])) for i in range(0, len(code), 32)) + "\n"
    read = lambda name: (work / "sms" / name).read_bytes()
    return (names + data("glyphs", glyphs) + data("tiles", read("art.chr"))
            + data("map", read("screen.nam")) + data("colours", read("art.pal")))


# NES colour numbers, and how Build198x's palette shows them.
NES_RGB = {
    0x0F: "000000", 0x30: "fffeff", 0x16: "b53120", 0x27: "ea9e22", 0x28: "bcbe00",
    0x2A: "5ce430", 0x1A: "0c9300", 0x21: "64b0ff", 0x11: "155fd9", 0x2C: "48cdde",
    0x24: "f36aff", 0x14: "a01acc", 0x10: "adadad",
}
NES_BARS = (0x30, 0x16, 0x27, 0x28, 0x2A, 0x1A, 0x21, 0x11, 0x2C, 0x24, 0x14, 0x10)


def nes_art(work):
    """The lettering, twelve colour bars, and a ball half behind a white block."""
    rgb = lambda c: bytes.fromhex(NES_RGB[c])
    chars = "".join(LETTERS)
    png(work / "font.png", 8 * len(chars), 8, lambda x, y: 0x30
        if y < 7 and x % 8 < 5 and LETTERS[chars[x // 8]][y] >> 4 - x % 8 & 1 else 0x0F, rgb)
    png(work / "screen.png", 256, 240, lambda x, y: 0x30 if 128 <= x < 144 and 128 <= y < 160
        else NES_BARS[x // 16 - 2] if 176 <= y < 192 and 32 <= x < 224 else 0x0F, rgb)
    png(work / "ball.png", 16, 16, lambda x, y: 0x28
        if (2 * x - 15) ** 2 + (2 * y - 15) ** 2 < 240 else None, rgb)
    palettes = [NES_BARS[i:i + 3] for i in range(0, 12, 3)]
    (work / "nes.palettes").write_text("".join(
        f"{kind}{n} $0F {' '.join(f'${c:02X}' for c in p)}\n"
        for kind, ps in (("bg", palettes), ("sp", [(0x28, 0x16, 0x30)] * 4))
        for n, p in enumerate(ps)))
    run(BUILD, "tiles", "--machine", "nintendo-nes", "--palettes", work / "nes.palettes",
        "--font", f"{work / 'font.png'}:{chars}", "--screen", work / "screen.png",
        "--sprites", work / "ball.png", "--force", "-o", work / "nes", "--name", "art")


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as folder:
        work = Path(folder)

        def save(name, data):
            (work / name).write_bytes(data)
            return work / name

        def master(command, name, code, load, *options):
            code = save("code.bin", code)
            run(BUILD, *command, "--code", code, "--load-address", load, *options,
                "--force", "-o", OUT / name)
            print(OUT / name)

        # ZX Spectrum
        tape = ("tape", "--machine", "sinclair-zx-spectrum")
        bars = save("bars.scr", spectrum_bars())
        master(tape, "spectrum-48k.tap", z80(work, "spectrum.asm", "SPECTRUM TAPE", 32768, 8192),
               32768, "--screen", bars, "--name", "TEST")
        # Bank 7's part covers $e600, which the +2A's and +3's ROM changes.
        banks = [(b, 0xC000, 1024) for b in (0, 1, 3, 4, 6)] + [(7, 0xE400, 1024)]
        parts = [
            o for b, a, n in banks
            for o in ("--bank", f"{b}={save(f'b{b}.bin', pattern(a, n, b))}@{a}")
        ]
        master(tape, "spectrum-128k.tap",
               z80(work, "spectrum.asm", "SPECTRUM 128K TAPE", 32768, 2048, banks),
               32768, "--model", "128k", "--screen", bars, "--name", "TEST", *parts)
        master(("plus3",), "spectrum-plus3.dsk",
               z80(work, "spectrum.asm", "SPECTRUM +3 DISK", 32768, 32768 - 256),
               32768, "--screen", bars, "--name", "TEST")
        banks = [(b, 0xC000, 16384) for b in (0, 1, 3, 4, 6, 7)]
        parts = [
            o for b, a, n in banks
            for o in ("--bank", f"{b}={save(f'b{b}.bin', pattern(a, n, b))}")
        ]
        master(("plus3",), "spectrum-plus3-all-banks.dsk",
               z80(work, "spectrum.asm", "SPECTRUM +3 DISK, EVERY BANK", 32768, 16384, banks),
               32768, "--screen", bars, "--name", "TEST", *parts)

        # Amstrad CPC
        screen = ("--screen", save("cpc.scr", cpc_bars()), "--screen-mode", 1,
                  "--palette", "0,6,18,26", "--border", 0)
        master(("tape", "--machine", "amstrad-cpc"), "cpc.cdt",
               z80(work, "cpc.asm", "CPC TAPE", 0x4000, 4096), 0x4000, "--name", "TEST", *screen)
        master(("amsdos",), "cpc.dsk",
               z80(work, "cpc.asm", "CPC DISC", 0x4000, 0xA700 - 0x4000), 0x4000, *screen)

        # MSX. The tape loads at $c000, where an MSX with only 16 KB has its RAM.
        screen = ("--screen", save("msx.sc2", msx_bars()), "--border", 1)
        for kind in "wav", "cas":
            master(("tape", "--machine", "microsoft-msx1"), f"msx.{kind}",
                   z80(work, "msx.asm", "MSX TAPE", 0xC000, 4096), 0xC000, "--name", "TEST", *screen)
        master(("msxdos",), "msx.dsk",
               z80(work, "msx.asm", "MSX DISK", 0x8000, 0xDB00 - 0x8000), 0x8000, *screen)
        for size, end in ("16k", 0x8000), ("32k", 0xC000):
            master(("crt", "--machine", "microsoft-msx1"), f"msx-{size}.rom",
                   z80(work, "msx.asm", f"MSX {size.upper()} CARTRIDGE", 0x4040, end - 0x4040), 0x4040)

        # Master System. The header goes in the 16 bytes left blank at $7ff0.
        art = sms_art(work)
        banks = [(b, 0x8000, 0x4000) for b in range(2, 8)]
        for size, more in ("32k", ()), ("128k", banks):
            code = z80(work, "sms.asm", f"MASTER SYSTEM {size.upper()} CARTRIDGE", 0, 0x7FF0,
                       more, art, 4096)
            if more:
                code += bytes(16) + b"".join(pattern(a, n, b) for b, a, n in more)
            run(BUILD, "crt", "--machine", "sega-master-system", "--code",
                save("code.bin", code), "--force", "-o", OUT / f"sms-{size}.sms")
            print(OUT / f"sms-{size}.sms")

        # Mega Drive. The pattern starts at $4000, and at $200 in the Z80's memory.
        size, z80_end = 512 * 1024, 0x1F00
        save("z80.bin", damage(pattern(0x200, z80_end - 0x200)))
        source = save("sound.asm", (
            f"LIMIT   equ {z80_end}\n{(HERE / 'mega-drive-z80.asm').read_text()}"
            "        defs PATTERN-$,0\n        incbin 'z80.bin'\n").encode())
        run(ASM, "--dialect", "pasmonext", "--cpu", "z80", source, "-o", work / "sound.bin",
            "--debug")
        run(ASM, "share", "--machine", "mega-drive", "--to", "68000", "--prefix", "z80_",
            work / "sound.debug198x", "-o", work / "z80.inc")
        letters = {**LETTERS, **MEGA_DRIVE_LETTERS}
        save("letters.bin", b"".join(
            sum((row >> 4 - x & 1) << 28 - 4 * x for x in range(5)).to_bytes(4, "big")
            for c in range(32, 91) for row in (*letters.get(chr(c), LETTERS[" "]), 0)))
        source = save("mega-drive.s", (
            f"ROM_END equ {size}\n        include 'z80.inc'\n{(HERE / 'mega-drive.asm').read_text()}"
            "font:   incbin 'letters.bin'\nfontend:\n"
            "z80code: incbin 'sound.bin'\nz80end:\n").encode())
        run(ASM, "--dialect", "vasm", source, "-o", work / "mega-drive.bin")
        code = (work / "mega-drive.bin").read_bytes()
        if len(code) > 0x4000:
            sys.exit("the Mega Drive code has grown into the pattern")
        rom = damage(b"".join(pattern(0, 0x10000, n) for n in range(size >> 16))[0x4000:])
        run(BUILD, "crt", "--machine", "sega-mega-drive", "--code",
            save("code.bin", code.ljust(0x4000, b"\0") + rom), "--force",
            "-o", OUT / "mega-drive.bin")
        print(OUT / "mega-drive.bin")

        # Atari ST. The program is most of a 360 KB disk.
        length = 200 * 1024
        save("data.bin", damage(b"".join(
            pattern(0, min(0x10000, length - o), o >> 16) for o in range(0, length, 0x10000))))
        screen = save("st.pi1", st_bars())
        for size, sides in ("360k", 1), ("720k", 2):
            source = save("st.s", (
                f"{(HERE / 'st.asm').read_text()}title:  dc.b 27,'E','ATARI ST {size.upper()} DISK',13,10,13,10,0\n"
                "        even\ndata:   incbin 'data.bin'\ndataend:\n"
                "        section bss\nrez:    ds.w 1\nfirst:  ds.w 1\nfailed: ds.b 1\n").encode())
            run(ASM, "--dialect", "vasm", "--tos", source, "-o", work / "st.prg")
            run(BUILD, "gemdos", "--program", work / "st.prg", "--screen", screen,
                "--sides", sides, "--force", "-o", OUT / f"st-{size}.st")
            print(OUT / f"st-{size}.st")

        # Amiga. AmigaDOS puts each part of the program where it finds room.
        parts = b"".join(pattern(0, 0x10000, n) for n in range(4))
        save("data.bin", damage(parts))
        font = b"".join(
            bytes(row << 2 for row in LETTERS.get(chr(c), LETTERS[" "])) + b"\0"
            for c in range(32, 91))
        save("font.bin", font)
        screen = save("amiga.iff", amiga_bars())
        for name, title, options in (
            ("amiga.adf", "AMIGA DISK", ()), ("amiga-ffs.adf", "AMIGA FFS DISK", ("--ffs",))
        ):
            source = save("amiga.s", (
                (HERE / "amiga.asm").read_text()
                + f"        section text2,data\ntitle:  dc.b '{title}',13,13,0\n"
                + "        even\nfont:   incbin 'font.bin'\n"
                + "".join(f"        section part{n},data\npart{n}:  incbin 'data.bin',{n * 0x10000},$10000\n"
                          for n in range(4))).encode())
            run(ASM, "--dialect", "vasm", "--exe", source, "-o", work / "test")
            run(BUILD, "adf", work / "test", "--volume", "Test", "--name", "test", *options,
                "--screen", screen, "--force", "-o", OUT / name)
            print(OUT / name)

        # NES. The program starts at $8000 and the pattern at $9000.
        nes_art(work)
        read = lambda name: (work / "nes" / name).read_bytes()
        tiles = bytearray(read("art.chr"))
        for start, end in (0x400, 0x1000), (0x1400, 0x2000):
            if any(tiles[start:end]):
                sys.exit("the NES art has grown into the pattern")
            tiles[start:end] = pattern(start, end - start)
        save("tiles.bin", tiles)
        save("map.bin", read("screen.nam"))
        save("colours.bin", read("art.pal"))
        save("glyphs.bin", bytes(
            list(LETTERS).index(chr(c)) if chr(c) in LETTERS else 0 for c in range(32, 91)))
        save("prg.bin", damage(pattern(0x9000, 0xFFFA - 0x9000)))
        source = save("nes.s", (
            f"SPRITE_BANK = $08\n{(HERE / 'nes.asm').read_text()}"
            + "".join(f'{name}: .incbin "{name}.bin"\n' for name in ("glyphs", "map", "colours"))
            + '        .res $1000-(*-reset)\n        .incbin "prg.bin"\n'
            '.segment "VECTORS"\n        .word nmi,reset,nmi\n'
            '.segment "CHARS"\n        .incbin "tiles.bin"\n').encode())
        run(ASM, "--dialect", "ca65", source, "-o", OUT / "nes.nes")
        print(OUT / "nes.nes")

        # Commodore 64
        basic, ram = "RAMMAP = $37\n", "RAMMAP = $36\n"
        master(("tape", "--machine", "commodore-c64"), "c64.tap",
               mos6502(work, "c64.asm", "C64 TAPE", 0x1000, 2560, basic), 0x1000, "--name", "TEST")
        # Runs into $a000-$bfff, the RAM under BASIC.
        master(("d64",), "c64.d64", mos6502(work, "c64.asm", "C64 DISK", 0x8000, 0x4000, ram),
               0x8000, "--name", "TEST", "--screen", save("bars.koa", koala_bars()))
        for size, end in ("8k", 0xA000), ("16k", 0xC000):
            master(("crt",), f"c64-{size}.crt",
                   mos6502(work, "c64.asm", f"C64 {size.upper()} CARTRIDGE", 0x8020,
                           end - 0x8020, basic), 0x8020)

        # VIC-20, with no RAM added
        master(("tape", "--machine", "commodore-vic-20"), "vic20.tap",
               mos6502(work, "vic20.asm", "VIC-20 TAPE", 0x1100, 2560), 0x1100, "--name", "TEST")
        master(("d64", "--machine", "commodore-vic-20"), "vic20.d64",
               mos6502(work, "vic20.asm", "VIC-20 DISK", 0x1100, 0x1E00 - 0x1100), 0x1100,
               "--name", "TEST")
        master(("crt", "--machine", "commodore-vic-20"), "vic20-8k.a0",
               mos6502(work, "vic20.asm", "VIC-20 8K CARTRIDGE", 0xA020, 0xC000 - 0xA020), 0xA020)

        # BBC Micro
        master(("tape", "--machine", "acorn-bbc-micro"), "bbc.uef",
               mos6502(work, "bbc.asm", "BBC MICRO TAPE", 0x1900, 4096), 0x1900, "--name", "TEST",
               "--screen", save("mode7.bin", bbc_mode7_bars()), "--screen-mode", 7)
        master(("dfs",), "bbc.ssd",
               mos6502(work, "bbc.asm", "BBC MICRO DISC", 0x1900, 0x5800 - 0x1900), 0x1900,
               "--name", "TEST",
               "--screen", save("mode5.bin", bbc_mode5_bars()), "--screen-mode", 5)


main()
