"""Tally the ROM-loader runs: every program must load through the machine's own
loader, without a load error, with every byte in memory equal to the released file."""

import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import basic_rom as b


def read(path):
    return (
        dict(l.split("=", 1) for l in path.read_text().splitlines() if "=" in l)
        if path.exists()
        else {}
    )


summary = {}
for machine, plan, folder, width in (
    ("sinclair-zx-spectrum", "zxall_plan.json", "zxall", 3),
    ("commodore-c64", "c64all_plan.json", "c64all", 2),
):
    units, ok, problems = json.loads(Path(plan).read_text()), 0, []
    for n, u in enumerate(units):
        f = read(Path(folder, f"p{n:0{width}d}.result"))
        data = Path("out/basic", u["output"]).read_bytes()
        want = b.tap_program(data) if machine == "sinclair-zx-spectrum" else data[2:]
        good = "timeout" not in f and "bytes" in f and bytes.fromhex(f["bytes"]) == want
        if machine == "sinclair-zx-spectrum":
            good = good and f.get("err_nr") != "1a"
        ok += good
        if not good:
            problems.append(
                {
                    "unit": u["output"],
                    "result": {
                        k: v for k, v in f.items() if k not in ("bytes", "screen")
                    },
                }
            )
    summary[machine] = {
        "programs": len(units),
        "loaded and identical": ok,
        "problems": problems,
    }
print(json.dumps(summary, indent=1))
Path("rom-load-results.json").write_text(json.dumps(summary, indent=2) + "\n")
