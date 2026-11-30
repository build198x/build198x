"""Read a Spectrum display file as text by matching cells against the ROM character set."""


def glyphs(rom: bytes) -> dict[bytes, str]:
    # The character set lives at +3D00: 96 characters from space, 8 bytes each.
    table = {}
    for code in range(0x20, 0x80):
        cell = rom[0x3D00 + (code - 0x20) * 8 : 0x3D00 + (code - 0x1F) * 8]
        table.setdefault(cell, {0x60: "£", 0x7F: "©", 0x5E: "↑"}.get(code, chr(code)))
    return table


def rows(bitmap: bytes, rom: bytes) -> list[str]:
    table, out = glyphs(rom), []
    for row in range(24):
        text = ""
        for col in range(32):
            cell = bytes(
                bitmap[((row & 0x18) << 8) | ((row & 7) << 5) | (line << 8) | col]
                for line in range(8)
            )
            text += table.get(cell, "?")
        out.append(text)
    return out
