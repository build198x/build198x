# On-machine evidence for the workflow baseline

The scripts used for step 3 of the [audit plan](../2026-11-30-workflow-audit.md),
kept as they were run. They read the 0.2.18 outputs from CI run 46405805523
(`report-aarch64-apple-darwin`) and the prepared inputs from
`scripts/audit/prepare_inputs.py`, expected beside them as `out/` and
`../prepared-4/`. ROMs come from `~/.emu198x/roms` and are not in this
repository.

| Script | Checks |
|---|---|
| `tape_load.lua`, `compare_load.py` | MAME loads a tape through the 48K ROM; a write tap on the CODE block's last byte dumps memory as loading ends |
| `boot-a.json`, `hunk_in_memory.py` | Emu198x boots the disk on Kickstart 1.3 and samples the CPU; the code hunk is found in memory and matched, relocations allowed |
| `zx_load_prog.lua`, `c64_load.lua`, `tally_loads.py` | every BASIC program through its machine's own loader: the 48K ROM's tape loader, and the C64's `LOAD"…",8,1` from a D64 written by VICE's `c1541` |
| `basic_rom.py` | detokenises every built program with the keyword tables read from the ROM images |
| `list_zx.lua`, `list_c64.lua`, `screen_text.py`, `c64_screen.py`, `compare_list.py` | the ROM's own `LIST` in MAME, read off the screen and compared row by row |

`rom-load-results.json` is the output of `tally_loads.py`; `rom-list-results.json` of `compare_list.py`.
