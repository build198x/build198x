# One exit code per kind of failure (#114)

**Status: done.** Shipped in 0.4.0 (#131, #133); #114 is closed. The
curriculum's Makefiles delete a BASIC output before rebuilding it
(code198x/code-samples#485), and the lessons that rebuild by hand mention
`--force` (code198x/website#1457).

Every command in `build198x` and `build198x-adf` exits with the same code for
the same kind of failure, so a script wrapping several commands can act on
the code alone. Agreed with Steve on 2026-12-01: `image`'s documented table,
plus 1 for a check that ran and said no. `basic` stops replacing an existing
output without `--force`. Changing published codes breaks scripts, so this
ships as 0.4.0.

## The table

| Code | Meaning |
|---|---|
| 0 | Success. |
| 1 | Check failed: `verify` found damage, or `basic lint` found listings that differ from what LIST shows. The command itself ran. |
| 2 | Usage or argument error. |
| 3 | Input unreadable or undecodable: missing, unreadable, the wrong format, BASIC that won't parse, a corrupt disk given to `info`, `extract`, `manifest` or `mutate`. |
| 4 | The input is valid but the output can't be built from it: the disk is full, CODE runs past RAM, the path isn't on the disk. |
| 5 | Output failure: it exists and `--force` wasn't given, or it can't be written. |
| 6 | Partial batch: some inputs succeeded and some failed (`image`). |

## Measured before the change (0.3.3, debug build)

Only the codes that change are listed; everything else already matches.

| Command and failure | Now | Becomes |
|---|---|---|
| `adf` / `build198x-adf`: input missing (master, verify, create `--add`) | 1 | 3 |
| `adf`: corrupt disk for info, extract, manifest, mutate | 1 | 3 |
| `adf master` / `create`: disk full | 1 | 4 |
| `adf extract`: path not on the disk | 1 | 4 |
| `adf extract`: output exists without `--force` | 1 | 5 |
| `build198x-adf mutate`: output exists | 1 (`File exists`) | 5, with `--force` |
| `adf`: output can't be written | 1 | 5 |
| `adf verify`: damaged disk | 1 | 1 (check failed) |
| `basic`: input missing, listing won't parse | 1 | 3 |
| `basic`: output exists | 0 (replaced) | 5, with `--force` |
| `basic`: output can't be written | 1 | 5 |
| `basic lint`: input missing | 1 | 3 |
| `basic lint --fix`: a listing can't be rewritten | 1 | 5 |
| `adf` / `build198x-adf`: a name or path AmigaDOS refuses (`--name`, `--volume`, `--add`) | 1 | 2 |
| `adf` / `build198x-adf`: output names one of the inputs | 1 | 5 |
| `plus3`: loader listing won't parse, or the CODE is empty | 4 | 3 |
| `tape`: a colour above 7, an entry outside the CODE, a load address of 0 | 4 | 2 |
| `tape`: a SCREEN$ of the wrong length, empty CODE, an authored loader that won't lint or doesn't run itself | 4 | 3 |

Found while implementing: these sites didn't fit the first measurement, so
the build errors `plus3` and `tape` share (`basic::Error`) now carry a kind
(argument, input or build) that picks the code.

## Steps

1. **Shared constants.** An `exit` module in each binary names the seven
   codes. `build198x-adf` doesn't depend on `build198x`, so the module is
   duplicated. A test runs both binaries' `--help` and requires the printed
   tables to be identical. Verify: the test fails if one table is edited.
2. **ADF verbs, both binaries.** Map each failure site to its code. Add
   `--force` to `build198x-adf mutate`. Verify: the CLI matrix test below.
3. **`basic` and `basic lint`.** Map failures; add `--force`; refuse an
   existing output with exit 5, naming `--force`, as `adf` does. Verify: the
   matrix test, plus a test that the old output's bytes survive a refusal.
4. **`plus3`.** A loader listing that won't parse exits 3.
5. **Help and docs.** `build198x --help` and `build198x-adf --help` print the
   table; each verb's help points at it. The README gets the table.
6. **Matrix test.** One integration test per binary runs every command
   against each failure kind (the measurement above) and asserts the code.
   Verify: mutate one mapping back and watch it fail.
7. **Release** as 0.4.0 (`feat!`), with the changelog naming every changed
   code.
8. **Curriculum** (Code198x `code-samples`, after the release):
   `generate-makefiles.sh` gives `basic` rules a leading `rm -f $@`, as it
   does for `adf`; regenerate the 413 Makefiles. The two getting-started
   lessons mention `--force` for re-runs. `rm -f` works with old and new
   releases, so the Makefile change can land before the release.
