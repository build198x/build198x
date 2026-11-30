"""Checks written from the machine's documentation, sharing no Build198x code.

Matching an earlier Build198x output only shows nothing changed. These read
Build198x's output the way the machine does, from the primary sources, so a
long-standing Build198x bug would show here. They are still written in this
family, so they rank below an outside emulator or tool (step 3 of the plan).

Sources, in the 198x reference library (reference/by-system/sinclair-zx-spectrum/):
- zx-spectrum-manual.txt, chapter 24 "The memory": the display file layout
  and the attribute byte (FLASH, BRIGHT, PAPER, INK).
- the-complete-spectrum-rom-disassembly-dr-ian-logan-dr-frank-o-hara.txt:
  the 17-byte header, the +00 header / +FF data flag, and the parity byte
  built up from every earlier byte of the block.
"""

import struct
import zlib
from pathlib import Path


def png_rgb(path: Path) -> tuple[int, int, list[bytes]]:
    """Rows of RGB triples from an 8-bit, non-interlaced RGB or RGBA PNG."""
    data = path.read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not a PNG")
    at, idat, header = 8, b"", None
    while at < len(data):
        (length,) = struct.unpack(">I", data[at : at + 4])
        kind, body = data[at + 4 : at + 8], data[at + 8 : at + 8 + length]
        if kind == b"IHDR":
            header = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            idat += body
        at += 12 + length
    if header is None:
        raise ValueError("no IHDR")
    width, height, depth, colour, _, _, interlace = header
    if depth != 8 or colour not in (2, 6) or interlace:
        raise ValueError(
            f"unsupported PNG: depth {depth}, colour type {colour}, interlace {interlace}"
        )
    step = 3 if colour == 2 else 4
    raw, stride = zlib.decompress(idat), width * step
    rows, previous = [], bytearray(stride)
    for y in range(height):
        start = y * (stride + 1)
        kind, line = raw[start], bytearray(raw[start + 1 : start + 1 + stride])
        for i in range(stride):
            left = line[i - step] if i >= step else 0
            up, corner = previous[i], previous[i - step] if i >= step else 0
            if kind == 1:
                line[i] = (line[i] + left) & 0xFF
            elif kind == 2:
                line[i] = (line[i] + up) & 0xFF
            elif kind == 3:
                line[i] = (line[i] + (left + up) // 2) & 0xFF
            elif kind == 4:
                p = left + up - corner
                pa, pb, pc = abs(p - left), abs(p - up), abs(p - corner)
                pred = left if pa <= pb and pa <= pc else (up if pb <= pc else corner)
                line[i] = (line[i] + pred) & 0xFF
        previous = line
        rows.append(bytes(line[i] for i in range(stride) if step == 3 or i % 4 != 3))
    return width, height, rows


def spectrum_colour(r: int, g: int, b: int) -> tuple[int, bool]:
    """(colour 0-7, bright) for an RGB value: the colour number is G*4 + R*2 + B."""
    on = [c > 0x60 for c in (g, r, b)]
    number = on[0] * 4 + on[1] * 2 + on[2]
    bright = max(r, g, b) > 0xE0
    return number, bright and number != 0  # black has no BRIGHT to see


def screen_matches_png(scr: Path, png: Path) -> tuple[bool, str]:
    """Decode a 6912-byte SCREEN$ to colours and compare every pixel with the PNG."""
    screen = scr.read_bytes()
    if len(screen) != 6912:
        return False, f"SCREEN$ is {len(screen)} bytes, not 6912"
    width, height, rows = png_rgb(png)
    if (width, height) != (256, 192):
        return False, f"PNG is {width}x{height}, not 256x192"
    wrong = 0
    first = ""
    for y in range(192):
        # Display file address: thirds of 64 lines, then pixel row, then character row.
        line = ((y & 0xC0) << 5) | ((y & 0x07) << 8) | ((y & 0x38) << 2)
        for x in range(256):
            attribute = screen[6144 + (y >> 3) * 32 + (x >> 3)]
            ink, paper, bright = (
                attribute & 7,
                (attribute >> 3) & 7,
                bool(attribute & 0x40),
            )
            lit = screen[line | (x >> 3)] & (0x80 >> (x & 7))
            number = ink if lit else paper
            seen = (number, bright and number != 0)
            want = spectrum_colour(*rows[y][x * 3 : x * 3 + 3])
            if seen != want:
                wrong += 1
                first = first or f"first at ({x},{y}): screen {seen}, PNG {want}"
    return wrong == 0, f"{wrong} of 49152 pixels differ" + (
        f"; {first}" if first else ""
    )


def tap_blocks(path: Path) -> list[tuple[int, bytes, bool]]:
    """(flag, body, parity ok) for each TAP block."""
    data, at, blocks = path.read_bytes(), 0, []
    while at < len(data):
        size = int.from_bytes(data[at : at + 2], "little")
        block = data[at + 2 : at + 2 + size]
        parity = 0
        for byte in block[:-1]:
            parity ^= byte
        blocks.append((block[0], block[1:-1], parity == block[-1]))
        at += 2 + size
    return blocks


def tape_conforms(path: Path, expect: list[tuple[int, str, int]]) -> tuple[bool, str]:
    """Check each header/data pair against what the ROM's LOAD expects.

    `expect` lists (type, name, param1) per pair: type 0 Program with its
    autostart line, type 3 Bytes with its load address.
    """
    blocks = tap_blocks(path)
    problems = []
    if len(blocks) != 2 * len(expect):
        return False, f"{len(blocks)} blocks, expected {2 * len(expect)}"
    for n, (kind, name, param1) in enumerate(expect):
        (hflag, header, hparity), (dflag, body, dparity) = (
            blocks[2 * n],
            blocks[2 * n + 1],
        )
        if hflag != 0x00 or len(header) != 17:
            problems.append(f"pair {n}: header flag {hflag:#04x}, {len(header)} bytes")
            continue
        if dflag != 0xFF:
            problems.append(f"pair {n}: data flag {dflag:#04x}")
        if not (hparity and dparity):
            problems.append(f"pair {n}: parity")
        stored = header[1:11].decode("latin-1").rstrip()
        length, p1, p2 = struct.unpack("<HHH", header[11:17])
        if header[0] != kind or stored != name or p1 != param1:
            problems.append(f"pair {n}: type {header[0]} '{stored}' param1 {p1}")
        if length != len(body):
            problems.append(
                f"pair {n}: header says {length} bytes, data has {len(body)}"
            )
        if kind == 0 and p2 > length:
            problems.append(f"pair {n}: program length {p2} beyond {length}")
        if kind == 3 and p1 + length > 65536:
            problems.append(f"pair {n}: {length} bytes at {p1} run past 65535")
    return not problems, "; ".join(problems) or f"{len(blocks)} blocks conform"


def screen_check_can_fail(scr: Path, png: Path) -> tuple[bool, str]:
    """Clear one pixel the picture shows lit; the screen check must then fail.

    A fixed byte is no control: on a mostly black picture it can land where
    ink and paper are both black and nothing visible changes.
    """
    screen = bytearray(scr.read_bytes())
    _, _, rows = png_rgb(png)
    for y in range(192):
        for x in range(256):
            if spectrum_colour(*rows[y][x * 3 : x * 3 + 3])[0]:
                attribute = screen[6144 + (y >> 3) * 32 + (x >> 3)]
                if attribute & 7 == (attribute >> 3) & 7:
                    continue  # ink and paper alike: this pixel cannot change
                line = ((y & 0xC0) << 5) | ((y & 0x07) << 8) | ((y & 0x38) << 2)
                screen[line | (x >> 3)] ^= 0x80 >> (x & 7)
                probe = scr.with_name(scr.name + ".control")
                probe.write_bytes(bytes(screen))
                try:
                    ok, detail = screen_matches_png(probe, png)
                finally:
                    probe.unlink()
                return not ok, f"flipped ({x},{y}): {detail}"
    return False, "the picture has no visible pixel to change"
