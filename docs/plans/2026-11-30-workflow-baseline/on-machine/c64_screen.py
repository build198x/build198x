"""C64 screen codes to text: 0 '@', 1-26 'A'-'Z', 27-31 '[£]↑←', 32-63 as ASCII; +128 is reverse video."""


def char(code: int) -> str:
    code &= 0x7F
    if code == 0:
        return "@"
    if code <= 26:
        return chr(0x40 + code)
    if code <= 31:
        return "[£]↑←"[code - 27]
    if code <= 63:
        return chr(code)
    return "?"


def rows(screen: bytes) -> list[str]:
    return ["".join(char(b) for b in screen[r * 40 : r * 40 + 40]) for r in range(25)]
