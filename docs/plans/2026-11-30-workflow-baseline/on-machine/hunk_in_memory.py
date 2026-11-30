"""Find a hunk executable's first code hunk in a memory dump, relocations allowed."""

import json
import struct
import sys
from pathlib import Path

exe = Path(sys.argv[1]).read_bytes()
dump = json.loads(Path(sys.argv[2]).read_text())["observations"]
pcs = json.loads(Path(sys.argv[3]).read_text())["pcs"]
u32 = lambda b, o: struct.unpack(">I", b[o : o + 4])[0]

assert u32(exe, 0) == 0x3F3
first, last = u32(exe, 12), u32(exe, 16)
at = 20 + 4 * (last - first + 1)
assert u32(exe, at) == 0x3E9, "first hunk is not CODE"
longs = u32(exe, at + 4)
code = exe[at + 8 : at + 8 + longs * 4]
at += 8 + longs * 4
relocs = {}  # offset -> target hunk
if u32(exe, at) == 0x3EC:
    at += 4
    while (count := u32(exe, at)) != 0:
        target = u32(exe, at + 4)
        for i in range(count):
            relocs[u32(exe, at + 8 + 4 * i)] = target
        at += 8 + 4 * count
    at += 4

memory, start = bytearray(), None
for o in dump:
    if o.get("kind") == "memory_read":
        start = o["addr"] if start is None else start
        memory += bytes(o["bytes"])
skip = set()
for off in relocs:
    skip.update(range(off, off + 4))

best = None
for base in range(start, start + len(memory) - len(code) + 1, 2):
    rel = base - start
    window = memory[rel : rel + len(code)]
    if any(window[i] != code[i] for i in range(min(64, len(code))) if i not in skip):
        continue
    mismatches = [i for i in range(len(code)) if i not in skip and window[i] != code[i]]
    deltas = {}
    for off, target in relocs.items():
        deltas.setdefault(target, set()).add(
            (u32(window, off) - u32(code, off)) & 0xFFFFFFFF
        )
    best = (base, mismatches, deltas)
    break

if not best:
    print("code hunk NOT found in the dump")
    sys.exit(1)
base, mismatches, deltas = best
consistent = all(len(v) == 1 for v in deltas.values())
inside = sum(base <= pc < base + len(code) for pc in pcs)
print(f"code hunk found at {base:#08x} ({len(code)} bytes, {len(relocs)} relocations)")
print(f"non-relocated bytes that differ: {len(mismatches)}")
print(
    "relocation deltas per target hunk:",
    {t: sorted(hex(d) for d in v) for t, v in deltas.items()},
    "consistent" if consistent else "INCONSISTENT",
)
print(
    f"PC samples inside the code hunk: {inside} of {len(pcs)} (offsets {sorted({hex(pc - base) for pc in pcs})})"
)
sys.exit(0 if not mismatches and consistent and inside == len(pcs) else 1)
