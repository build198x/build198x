"""Compare the ROM's own LIST on screen with the source and with basic_rom.py's reading."""

import json
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import basic_rom
import c64_screen
import screen_text

HOME = Path.home() / ".emu198x/roms"
ZX_ROM = (HOME / "sinclair-zx-spectrum-48k/48.rom").read_bytes()
C64_BASIC = (HOME / "commodore-c64/basic.rom").read_bytes()
SRC = Path("../prepared-4/basic/src")


def wrap(lines: list[str], width: int) -> list[str]:
    """Screen rows as the ROM prints them. The text must include any invisible
    trailing space the ROM prints, since a space can wrap onto a row of its own.
    On the C64 a line that exactly fills its last row leaves a blank row after it,
    because the editor wraps before RETURN arrives."""
    rows = []
    for line in lines:
        rows += [
            line[i : i + width].rstrip() for i in range(0, max(len(line), 1), width)
        ]
        if width == 40 and line and len(line) % 40 == 0:
            rows.append("")
    return rows


def zx_screen_rows(result: Path) -> list[str] | None:
    fields = dict(l.split("=", 1) for l in result.read_text().splitlines() if "=" in l)
    if "bitmap" not in fields:
        return None
    rows = [
        r.rstrip()
        for r in screen_text.rows(bytes.fromhex(fields["bitmap"]), ZX_ROM)[:22]
    ]
    start = next(
        (i for i, r in enumerate(rows) if re.match(r"^[ \d]{3}\d", r)), len(rows)
    )
    body = rows[start:]
    while body and not body[-1]:
        body.pop()
    return body


def c64_screen_rows(result: Path, expected_rows: int) -> list[str] | None:
    """The rows just above the final READY.; the banner and LIST may have scrolled away."""
    fields = dict(l.split("=", 1) for l in result.read_text().splitlines() if "=" in l)
    if "screen" not in fields:
        return None
    rows = [r.rstrip() for r in c64_screen.rows(bytes.fromhex(fields["screen"]))]
    end = max(i for i, r in enumerate(rows) if r == "READY.")
    if end - expected_rows < 0:
        return None
    return rows[end - expected_rows : end]


def main() -> int:
    zx_tokens = basic_rom.spectrum_tokens(ZX_ROM)
    c64_tokens = basic_rom.c64_tokens(C64_BASIC)
    summary = {}
    cases = [
        (
            "sinclair-zx-spectrum",
            json.loads(Path("listzx/plan.json").read_text()),
            "listzx",
            32,
        ),
        (
            "commodore-c64",
            json.loads(Path("list_sample.json").read_text())["commodore-c64"],
            "listc64",
            40,
        ),
    ]
    for machine, units, folder, width in cases:
        source_ok = reader_ok = missing = cursor = 0
        problems = []
        for n, unit in enumerate(units):
            result = Path(folder, f"p{n:02d}.result")
            screen = None
            source = [
                l for l in (SRC / unit["source"]).read_text().splitlines() if l.strip()
            ]
            if result.exists():
                screen = (
                    zx_screen_rows(result)
                    if machine == "sinclair-zx-spectrum"
                    else c64_screen_rows(result, len(wrap(source, width)))
                )
            if screen is None:
                missing += 1
                problems.append(f"{unit['source']}: no screen captured")
                continue
            # LIST marks the current line with '>' after its number; it is not program text.
            marked = [re.sub(r"^([ \d]{3}\d)>", r"\1 ", r) for r in screen]
            cursor += marked != screen
            if machine == "sinclair-zx-spectrum":
                data = Path(unit["tap"]).read_bytes()
                reader = basic_rom.spectrum_list(basic_rom.tap_program(data), zx_tokens)
            else:
                reader = basic_rom.c64_list(
                    Path("out/basic", unit["output"]).read_bytes(), c64_tokens
                )
            # The source omits the invisible trailing spaces; basic_rom.py restores
            # them by the ROM's rules, and reads back as the source for all 241.
            visible = [l.rstrip(" ") for l in reader]
            if marked == wrap(reader, width) and visible == source:
                source_ok += 1
            else:
                problems.append(
                    f"{unit['source']}: screen {marked[:3]} vs source {wrap(source, width)[:3]}"
                )
            reader_ok += marked == wrap(reader, width)
        summary[machine] = {
            "programs": len(units),
            "ROM LIST matches source": source_ok,
            "ROM LIST matches basic_rom.py": reader_ok,
            "no capture": missing,
            "current-line marker seen": cursor,
            "problems": problems[:8],
        }
    print(json.dumps(summary, indent=1))
    Path("list_results.json").write_text(json.dumps(summary, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
