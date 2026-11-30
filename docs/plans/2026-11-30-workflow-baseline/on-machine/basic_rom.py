"""Turn built BASIC programs back into LIST text using the machines' own ROMs.

The keyword tables are read out of the official ROM images, not from any
Build198x code. The Spectrum's spacing follows PO-TOKENS, PO-SEARCH and
PO-CHAR in Logan & O'Hara's ROM disassembly (0B6A, 0C10-0C41):

- a token with index 32 or more (OR onwards) that starts with a letter gets a
  leading space, unless the last character printed was a space;
- a token ending in a letter or '$' gets a trailing space, except RND, INKEY$
  and PI (indices 0-2).

Usage: basic_rom.py SPECTRUM_ROM C64_BASIC_ROM CORPUS_DIR BUILT_DIR
"""

import json
import sys
from itertools import pairwise
from pathlib import Path


def table(rom: bytes, start: int, count: int) -> list[str]:
    """Entries terminated by a byte with bit 7 set."""
    entries, word, at = [], "", start
    while len(entries) < count:
        byte = rom[at]
        word += chr(byte & 0x7F)
        if byte & 0x80:
            entries.append(word)
            word = ""
        at += 1
    return entries


def spectrum_tokens(rom: bytes) -> dict[int, str]:
    # The table at +0095 starts with a one-entry '?' message, then RND..COPY (+A5..+FF).
    entries = table(rom, 0x0095, 1 + 0x5B)
    return {0xA5 + i: word for i, word in enumerate(entries[1:])}


def c64_tokens(basic: bytes) -> dict[int, str]:
    # BASIC V2's keyword table at $A09E (offset $009E in the 8K ROM): END ($80) .. GO ($CB).
    words = table(basic, 0x009E, 0xCB - 0x80 + 1)
    tokens = {0x80 + i: word for i, word in enumerate(words)}
    tokens[0xFF] = "π"  # pi, printed from the character set, not the table
    return tokens


def tap_program(tap: bytes) -> bytes:
    """The data block that follows a Program header."""
    at, blocks = 0, []
    while at < len(tap):
        size = int.from_bytes(tap[at : at + 2], "little")
        blocks.append(tap[at + 2 : at + 2 + size])
        at += 2 + size
    for header, data in pairwise(blocks):
        if header[0] == 0 and header[1] == 0 and data[0] == 0xFF:
            length = int.from_bytes(header[12:14], "little")
            return data[1 : 1 + length]
    raise ValueError("no Program block")


def spectrum_list(program: bytes, tokens: dict[int, str]) -> list[str]:
    lines, at = [], 0
    while at + 4 <= len(program):
        number = int.from_bytes(program[at : at + 2], "big")
        length = int.from_bytes(program[at + 2 : at + 4], "little")
        body = program[at + 4 : at + 4 + length]
        at += 4 + length
        out = f"{number:4d}"
        suppress = False  # FLAGS bit 0: was the last character a space?
        i = 0
        while i < len(body) and body[i] != 0x0D:
            byte = body[i]
            if byte == 0x0E:  # hidden 5-byte number after the digits
                i += 6
                continue
            if 0x10 <= byte <= 0x15:  # colour controls take one parameter
                out += f"<ctl {byte:02x} {body[i + 1]:02x}>"
                i += 2
                continue
            if byte in (0x16, 0x17):  # AT and TAB take two
                out += f"<ctl {byte:02x}>"
                i += 3
                continue
            if byte >= 0xA5:
                word, index = tokens[byte], byte - 0xA5
                if index >= 32 and word[0] >= "A" and not suppress:
                    out += " "
                out += word
                suppress = word[-1] == " "
                last = word[-1]
                if (last == "$" or last >= "A") and index >= 3:
                    out += " "
                    suppress = True
            else:
                char = {0x60: "£", 0x7F: "©", 0x5E: "↑"}.get(byte, chr(byte))
                out += char
                suppress = byte == 0x20
            i += 1
        lines.append(out)
    return lines


def c64_list(prg: bytes, tokens: dict[int, str]) -> list[str]:
    lines, at = [], 2  # skip the load address
    while at + 4 <= len(prg):
        link = int.from_bytes(prg[at : at + 2], "little")
        if link == 0:
            break
        number = int.from_bytes(prg[at + 2 : at + 4], "little")
        at += 4
        out, quoted = f"{number} ", False
        while prg[at] != 0:
            byte = prg[at]
            if byte == 0x22:
                quoted = not quoted
            if byte >= 0x80 and not quoted:
                out += tokens.get(byte, f"<{byte:02x}>")
            else:
                out += {0x5C: "£", 0x5E: "↑", 0x5F: "←"}.get(byte, chr(byte))
            at += 1
        at += 1
        lines.append(out)
    return lines


def main() -> int:
    spectrum = spectrum_tokens(Path(sys.argv[1]).read_bytes())
    c64 = c64_tokens(Path(sys.argv[2]).read_bytes())
    corpus_dir, built = Path(sys.argv[3]), Path(sys.argv[4])
    corpus = json.loads((corpus_dir / "corpus.json").read_text())
    results = {"matched": 0, "differ": [], "missing": []}
    for unit in corpus["units"]:
        out = built / unit["output"]
        if not out.is_file():
            results["missing"].append(unit["output"])
            continue
        data = out.read_bytes()
        listed = (
            spectrum_list(tap_program(data), spectrum)
            if unit["machine"] == "sinclair-zx-spectrum"
            else c64_list(data, c64)
        )
        source = [
            l.rstrip("\n")
            for l in (corpus_dir / "src" / unit["source"]).read_text().splitlines()
            if l.strip()
        ]
        # A trailing space after a line's last keyword is invisible on screen.
        listed = [line.rstrip(" ") for line in listed]
        if listed == source:
            results["matched"] += 1
        else:
            first = next(
                (i for i, (a, b) in enumerate(zip(listed, source)) if a != b),
                min(len(listed), len(source)),
            )
            results["differ"].append(
                {
                    "unit": unit["output"],
                    "line": first,
                    "listed": listed[first] if first < len(listed) else None,
                    "source": source[first] if first < len(source) else None,
                }
            )
    print(
        json.dumps(
            {
                "tokens": {
                    "spectrum": [spectrum[0xA5], spectrum[0xFF]],
                    "c64": [c64[0x80], c64[0xCB]],
                },
                "matched": results["matched"],
                "differ": len(results["differ"]),
                "missing": len(results["missing"]),
            }
        )
    )
    for d in results["differ"][:15]:
        print(json.dumps(d))
    Path("basic_rom_results.json").write_text(json.dumps(results, indent=2))
    return 0 if not results["differ"] and not results["missing"] else 1


if __name__ == "__main__":
    sys.exit(main())
