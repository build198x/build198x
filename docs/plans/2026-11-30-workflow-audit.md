# Audit three real workflows on released binaries (#65)

The first step of #64. Run three workflows the curriculum already depends on,
using the **published** 0.2.17 archives on every packaged host. Record what is
verified, what failed, what was skipped and what is still assumed, then file
small issues for what the audit finds.

Today the release's per-host check builds a one-line `PRINT "HELLO"` program
and a one-file data disk (`scripts/smoke-package.sh`). Nothing checks real
curriculum inputs, compares hosts, or loads the output on the machine.

## The three workflows

Inputs come from `code198x/code-samples` pinned at `b8013a2e`.

**What the references are.** Each workflow has an existing output to compare
with, but Build198x made all of them: the committed `meteor-storm.scr` came
from `build198x image`, the committed `signal.adf` from `build198x adf`, and
the tape's loader from `build198x basic`. `meteor-storm.tap` is not committed
at all (`*.tap` is git-ignored); it is rebuilt from unit 36's recipe. A match
therefore shows the output is **unchanged**, not that it is correct.

| # | Workflow | Commands | Inputs | Reference |
|---|---|---|---|---|
| 1 | Spectrum game tape | `image`, `basic`, `tape` | Meteor Storm unit 36: `loading-screen.png`, `loader.bas`, the assembled CODE | committed `meteor-storm.scr`; the tape from unit 36's recipe |
| 2 | Amiga game disk | `adf` (combined CLI) and `build198x-adf master` | Signal unit 16: the assembled hunk executable | committed `signal.adf` |
| 3 | BASIC listings | `basic lint`, `basic` build | every Spectrum and C64 listing `scripts/check-basic.sh` covers | the ROM's own `LIST` |

Assembly is Asm198x's job, so each assembled input is built once with one
pinned Asm198x release and the same bytes are fed to every host. A
difference between hosts is then Build198x's, not the assembler's.

`beeper` and `plus3` are left out: no curriculum build uses them yet.

## Hosts

The five packaged targets: Windows x86-64, macOS Apple Silicon, macOS Intel,
Linux x86-64 and Linux ARM64. The first three are the family's required
matrix (umbrella issue #108, "Establish family-wide product quality and cross-platform excellence" (private)). Each host installs the release archive the
way a user would, not a source build.

## Checks per workflow

1. **Same bytes everywhere.** Every host produces byte-identical output, with
   SHA-256 recorded per host. The control: a deliberately changed input must
   change the hash.
2. **Unchanged since the earlier build.** Compare with the existing output.
   This is a regression check only. The tape is also compared with the
   recipe's Asm198x-made screen and CODE blocks, which is agreement between
   sibling tools, not proof.
3. **Runs on the machine, checked by a tool that isn't ours.** Agreement
   between sibling tools can share a defect.
   - Spectrum: load the tape in Emu198x (latest) to the game's entry point,
     and in MAME as the second reader.
   - Amiga: `xdftool` reads the disk and lists the file; Emu198x boots it on
     Kickstart 1.3 to the game's first screen (about 1,500 frames).
   - BASIC: load each built program and `LIST` it on the machine; the listing
     must match the source text.
   Byte-identical output means one execution run covers every host.
4. **Fails safely.** On each host: an existing output is refused without
   `--force`, an output can't overwrite an input, a missing input and a bad
   flag give a clear message and a non-zero exit, and nothing partial is left
   behind. Windows paths with spaces and backslashes are included.
5. **Usable from the docs.** Follow each README from a clean install on each
   required host. Record each setup step, anything the docs leave out, and how
   long the first artifact takes.

Two checks in step 2 read the output from the machine's documentation, with
no Build198x code (`scripts/audit/independent.py`): the SCREEN$ is decoded
pixel by pixel and compared with the source picture, and each tape block is
checked against what the ROM's `LOAD` expects. They rank above the
comparisons and below check 3, because they are still written in this family.

Each result is recorded as **passed**, **failed**, **skipped** (with the
reason) or **not run**, and labelled with the kind of evidence it is:
**behaviour** (the command kept its own contract), **unchanged**, **sibling**,
**independent** or **control**. Only independent results, and check 3, speak
to correctness.

## Steps

1. **Assemble the inputs.** Build Meteor Storm's CODE and Signal's executable
   with the latest Asm198x and record its version and hashes. Check they match
   the committed outputs' embedded bytes before going further. Verify: hashes
   recorded; any mismatch with the committed artifacts is explained first.
2. **Run on the hosts.** Add a manual-only workflow,
   `.github/workflows/audit-workflows.yml`, that takes a release tag, installs
   that release's archive on all five runners, runs the three workflows and
   the failure cases, and uploads outputs, hashes and logs. It is not a
   release gate yet. Verify: a run against 0.2.17 finishes on all five hosts,
   and a run with one input altered shows a hash difference.
3. **Load on the machine.** Run check 3 locally against the identical outputs.
   Verify: each check also fails on a deliberately broken output (wrong
   load address, a corrupt block, an edited listing).
4. **Docs walk-through.** Check 5 on macOS locally; on Windows and Linux,
   record what the workflow run shows and note what needs a person.
5. **Publish the baseline.** Write `docs/plans/2026-12-workflow-baseline.md`
   with a JSON record beside it, following
   `2026-10-22-adf-consumer-verification.json`: exact artifacts, hosts,
   versions, commands and outcomes. File one bounded issue per defect or
   high-value fix, and say in the baseline whether the curriculum can move its
   pin from 0.2.9. That recommendation rests on check 3 and the independent
   results, never on a match with an earlier output.
6. **Decide the gate.** Propose which checks should run on every release,
   replacing or extending `smoke-package.sh`. That is a separate change, agreed
   before it is made.

## Out of scope

- Fixing what the audit finds. Each finding becomes its own issue.
- New targets or mastering routes (#6).
- Changing the curriculum's pin. The baseline recommends it; the change
  belongs to `code-samples` and the website.
