"""Compare a MAME load result with the screen and CODE that should have arrived."""

import sys
from pathlib import Path

result, screen, code = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
fields = dict(
    line.split("=", 1) for line in result.read_text().splitlines() if "=" in line
)
if "timeout" in fields:
    print(f"{result.name}: TIMEOUT, err_nr={fields['err_nr']}")
    sys.exit(1)
got_screen, got_code = bytes.fromhex(fields["screen"]), bytes.fromhex(fields["code"])
s_ok, c_ok = got_screen == screen.read_bytes(), got_code == code.read_bytes()
print(
    f"{result.name}: err_nr={fields['err_nr']} (ff = no error) screen={'match' if s_ok else 'DIFFERS'} "
    f"code={'match' if c_ok else 'DIFFERS'} ({len(got_code)} bytes)"
)
