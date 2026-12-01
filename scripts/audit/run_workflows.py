#!/usr/bin/env python3
"""Run the three #65 audit workflows with installed release binaries.

Every check records passed, failed or skipped in report.json, with the kind
of evidence it is. Only `independent` speaks to correctness:

- behaviour: the command did what its own contract says
- unchanged: matches an earlier Build198x output, so nothing changed
- sibling: agrees with another 198x tool or library, which can share a mistake
- independent: read by a checker written from the machine's documentation,
  sharing no Build198x code (independent.py)
- control: a check shown to fail on a deliberately wrong input

A failed check is a finding, not a crash: the script always writes its report
and exits 0 unless it could not run at all.

usage: run_workflows.py --tools DIR --inputs DIR --out DIR --target TRIPLE
"""

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import independent

EXE = ".exe" if os.name == "nt" else ""
LINT_CHUNK = 40  # keeps each command line well inside Windows' limit


class Audit:
    def __init__(self, tools: Path, inputs: Path, out: Path, target: str):
        self.b = str(tools / f"build198x{EXE}")
        self.adf = str(tools / f"build198x-adf{EXE}")
        self.inputs, self.out, self.target = inputs, out, target
        self.results: list[dict] = []
        self.artifacts: dict[str, str] = {}

    def run(
        self, args: list[str], cwd: Path | None = None
    ) -> subprocess.CompletedProcess:
        return subprocess.run(
            args,
            cwd=cwd or self.out,
            capture_output=True,
            text=True,
            errors="replace",
            check=False,
        )

    def record(
        self,
        check: str,
        ok: bool | None,
        detail: str = "",
        evidence: str = "behaviour",
        **extra,
    ) -> None:
        outcome = "skipped" if ok is None else ("passed" if ok else "failed")
        self.results.append(
            {
                "check": check,
                "outcome": outcome,
                "evidence": evidence,
                "detail": detail,
                **extra,
            }
        )

    def keep(self, name: str, path: Path) -> str:
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        self.artifacts[name] = digest
        return digest

    def build(
        self, check: str, args: list[str], output: Path, artifact: str
    ) -> str | None:
        done = self.run(args)
        if done.returncode != 0 or not output.is_file():
            self.record(
                check, False, f"exit {done.returncode}: {done.stderr.strip()[:300]}"
            )
            return None
        digest = self.keep(artifact, output)
        self.record(check, True, sha256=digest)
        return digest

    def same(self, check: str, a: Path, b: Path, evidence: str) -> None:
        if not (a.is_file() and b.is_file()):
            self.record(check, None, "an output to compare is missing", evidence)
            return
        self.record(
            check, a.read_bytes() == b.read_bytes(), f"{a.name} vs {b.name}", evidence
        )


def spectrum(au: Audit) -> None:
    src, o = au.inputs / "spectrum", au.out / "spectrum"
    o.mkdir()
    screen, loader = o / "screen.scr", o / "loader.tap"
    au.build(
        "spectrum.image",
        [
            au.b,
            "image",
            str(src / "loading-screen.png"),
            "--machine",
            "sinclair-zx-spectrum",
            "--format",
            "scr",
            "--dither",
            "none",
            "-o",
            str(screen),
            "--report",
            str(o / "image.json"),
        ],
        screen,
        "spectrum/screen.scr",
    )
    au.same(
        "spectrum.image unchanged from the committed meteor-storm.scr",
        screen,
        src / "ref" / "meteor-storm.scr",
        "unchanged",
    )
    if screen.is_file():
        ok, detail = independent.screen_matches_png(screen, src / "loading-screen.png")
        au.record(
            "spectrum.screen decodes to the source picture", ok, detail, "independent"
        )
        ok, detail = independent.screen_check_can_fail(
            screen, src / "loading-screen.png"
        )
        au.record(
            "control.screen check catches a changed visible pixel",
            ok,
            detail,
            "control",
        )
    au.build(
        "spectrum.basic loader",
        [
            au.b,
            "basic",
            str(src / "loader.bas"),
            "--machine",
            "sinclair-zx-spectrum",
            "-o",
            str(loader),
            "--name",
            "meteor",
        ],
        loader,
        "spectrum/loader.tap",
    )
    authored, generated = o / "meteor-storm.tap", o / "generated.tap"
    au.build(
        "spectrum.tape authored loader",
        [
            au.b,
            "tape",
            "--machine",
            "sinclair-zx-spectrum",
            "--code",
            str(src / "storm.bin"),
            "--load-address",
            "32768",
            "--screen",
            str(screen),
            "--basic",
            str(src / "loader.bas"),
            "--name",
            "meteor",
            "--code-name",
            "storm",
            "--screen-name",
            "screen",
            "-o",
            str(authored),
        ],
        authored,
        "spectrum/meteor-storm.tap",
    )
    if loader.is_file():
        recipe = o / "recipe.tap"
        recipe.write_bytes(
            loader.read_bytes()
            + (src / "ref" / "screen").read_bytes()
            + (src / "ref" / "storm").read_bytes()
        )
        au.same(
            "spectrum.tape agrees with unit 36's recipe (asm198x screen and CODE blocks)",
            authored,
            recipe,
            "sibling",
        )
    au.build(
        "spectrum.tape generated loader",
        [
            au.b,
            "tape",
            "--machine",
            "sinclair-zx-spectrum",
            "--code",
            str(src / "storm.bin"),
            "--load-address",
            "32768",
            "--screen",
            str(screen),
            "--name",
            "meteor",
            "--code-name",
            "storm",
            "-o",
            str(generated),
        ],
        generated,
        "spectrum/generated.tap",
    )
    pairs = [(0, "meteor", 10), (3, "screen", 16384), (3, "storm", 32768)]
    for tape, label in ((authored, "authored"), (generated, "generated")):
        if tape.is_file():
            ok, detail = independent.tape_conforms(tape, pairs)
            au.record(
                f"spectrum.{label} tape has the blocks the ROM's LOAD expects",
                ok,
                detail,
                "independent",
            )
    if authored.is_file():
        broken = o / "parity.tap"
        data = bytearray(authored.read_bytes())
        data[-1] ^= 1
        broken.write_bytes(bytes(data))
        ok, detail = independent.tape_conforms(broken, pairs)
        au.record(
            "control.tape check catches a wrong parity byte", not ok, detail, "control"
        )

    # Control: one changed CODE byte must change the tape.
    bent = o / "storm-bent.bin"
    data = bytearray((src / "storm.bin").read_bytes())
    data[-1] ^= 0xFF
    bent.write_bytes(bytes(data))
    control = o / "control.tap"
    done = au.run(
        [
            au.b,
            "tape",
            "--machine",
            "sinclair-zx-spectrum",
            "--code",
            str(bent),
            "--load-address",
            "32768",
            "--screen",
            str(screen),
            "--basic",
            str(src / "loader.bas"),
            "--name",
            "meteor",
            "--code-name",
            "storm",
            "-o",
            str(control),
        ]
    )
    au.record(
        "control.changed CODE changes the tape",
        done.returncode == 0
        and authored.is_file()
        and control.is_file()
        and control.read_bytes() != authored.read_bytes(),
        evidence="control",
    )


def amiga(au: Audit) -> None:
    src, o = au.inputs / "amiga", au.out / "amiga"
    o.mkdir()
    combined, standalone = o / "combined.adf", o / "standalone.adf"
    au.build(
        "amiga.adf (build198x)",
        [
            au.b,
            "adf",
            str(src / "signal"),
            "-o",
            str(combined),
            "--volume",
            "Signal",
            "--name",
            "signal",
        ],
        combined,
        "amiga/signal.adf",
    )
    au.build(
        "amiga.master (build198x-adf)",
        [
            au.adf,
            "master",
            str(src / "signal"),
            "-o",
            str(standalone),
            "--volume",
            "Signal",
            "--name",
            "signal",
        ],
        standalone,
        "amiga/signal-standalone.adf",
    )
    au.same("amiga.both tools write the same disk", combined, standalone, "behaviour")
    au.same(
        "amiga.disk unchanged from the committed signal.adf",
        combined,
        src / "ref" / "signal.adf",
        "unchanged",
    )
    if combined.is_file():
        done = au.run([au.adf, "verify", str(combined)])
        au.record(
            "amiga.verify (Format198x's checker)",
            done.returncode == 0,
            (done.stdout + done.stderr).strip()[:200],
            "sibling",
        )


def basic(au: Audit) -> None:
    src = au.inputs / "basic" / "src"
    corpus = json.loads((au.inputs / "basic" / "corpus.json").read_text())
    for machine, files in corpus["lint"].items():
        failures = []
        for start in range(0, len(files), LINT_CHUNK):
            chunk = files[start : start + LINT_CHUNK]
            done = au.run(
                [au.b, "basic", "lint", "--machine", machine, *chunk], cwd=src
            )
            if done.returncode != 0:
                failures.append((done.stdout + done.stderr).strip()[:400])
        au.record(
            f"basic.lint {machine}",
            not failures,
            f"{len(files)} listings; " + " | ".join(failures)[:800],
        )
    built, failures = au.out / "basic", []
    for unit in corpus["units"]:
        out = built / unit["output"]
        out.parent.mkdir(parents=True, exist_ok=True)
        done = au.run(
            [
                au.b,
                "basic",
                unit["source"],
                "--machine",
                unit["machine"],
                "-o",
                str(out),
            ],
            cwd=src,
        )
        if done.returncode != 0 or not out.is_file():
            failures.append(f"{unit['source']}: {done.stderr.strip()[:200]}")
        else:
            au.keep(f"basic/{unit['output']}", out)
    au.record(
        "basic.build every unit",
        not failures,
        f"{len(corpus['units'])} units; " + " | ".join(failures)[:800],
    )

    # Control: an added line must change the built program.
    first = corpus["units"][0]
    edited = au.out / "control.bas"
    edited.write_text((src / first["source"]).read_text() + "9999 REM CONTROL\n")
    suffix = Path(first["output"]).suffix
    control = au.out / f"control{suffix}"
    done = au.run(
        [au.b, "basic", str(edited), "--machine", first["machine"], "-o", str(control)]
    )
    original = built / first["output"]
    au.record(
        "control.edited listing changes the program",
        done.returncode == 0
        and original.is_file()
        and control.is_file()
        and control.read_bytes() != original.read_bytes(),
        evidence="control",
    )


def failure_handling(au: Audit) -> None:
    """Each command against its own documented contract."""
    o = au.out / "failures"
    o.mkdir()
    sp, am = au.inputs / "spectrum", au.inputs / "amiga"
    png, listing, exe = o / "art.png", o / "listing.tap", o / "game"
    shutil.copyfile(sp / "loading-screen.png", png)
    shutil.copyfile(sp / "loader.bas", listing)
    shutil.copyfile(am / "signal", exe)

    def refuses(
        check: str,
        args: list[str],
        keep: Path,
        codes: set[int],
        fresh: Path | None = None,
    ) -> None:
        if fresh is not None:  # each check gets its own untouched input
            shutil.copyfile(fresh, keep)
        before = keep.read_bytes() if keep.is_file() else None
        done = au.run(args, cwd=o)
        after = keep.read_bytes() if keep.is_file() else None
        au.record(
            check,
            done.returncode in codes and before == after,
            f"exit {done.returncode}; {'unchanged' if before == after else 'CHANGED'}; "
            f"{(done.stderr or done.stdout).strip()[:160]}",
        )

    tape = [
        au.b,
        "tape",
        "--machine",
        "sinclair-zx-spectrum",
        "--code",
        str(sp / "storm.bin"),
        "--load-address",
        "32768",
    ]
    image = [
        au.b,
        "image",
        str(png),
        "--machine",
        "sinclair-zx-spectrum",
        "--format",
        "scr",
        "--dither",
        "none",
    ]

    # An existing output: every command refuses it without --force (#113,
    # and #114 for basic).
    (o / "existing.tap").write_bytes(b"keep")
    refuses(
        "failure.tape refuses an existing output",
        tape + ["-o", "existing.tap"],
        o / "existing.tap",
        {5},
    )
    (o / "existing-basic.tap").write_bytes(b"keep")
    refuses(
        "failure.basic refuses an existing output",
        [
            au.b,
            "basic",
            str(sp / "loader.bas"),
            "--machine",
            "sinclair-zx-spectrum",
            "-o",
            "existing-basic.tap",
        ],
        o / "existing-basic.tap",
        {5},
    )
    (o / "existing.scr").write_bytes(b"keep")
    refuses(
        "failure.image refuses an existing output",
        image + ["-o", "existing.scr"],
        o / "existing.scr",
        {5},
    )

    for name, tool in (("adf", [au.b, "adf"]), ("build198x-adf", [au.adf, "master"])):
        disk = o / f"existing-{name}.adf"
        disk.write_bytes(b"keep")
        refuses(
            f"failure.{name} refuses an existing disk",
            tool + [str(exe), "-o", str(disk)],
            disk,
            {5},
            None,
        )

    # An output that is also an input: refused, even with --force (#107).
    shutil.copyfile(sp / "storm.bin", o / "code.tap")
    own_input = [
        au.b,
        "tape",
        "--machine",
        "sinclair-zx-spectrum",
        "--code",
        "code.tap",
        "--load-address",
        "32768",
    ]
    refuses(
        "failure.tape refuses its own input",
        own_input + ["-o", "code.tap", "--force"],
        o / "code.tap",
        {2, 5},
        sp / "storm.bin",
    )
    refuses(
        "failure.image refuses its own input (--force)",
        image + ["-o", str(png), "--force"],
        png,
        {5},
        sp / "loading-screen.png",
    )
    refuses(
        "failure.basic refuses its own input",
        [
            au.b,
            "basic",
            str(listing),
            "--machine",
            "sinclair-zx-spectrum",
            "-o",
            str(listing),
        ],
        listing,
        {5},
        sp / "loader.bas",
    )
    refuses(
        "failure.adf refuses its own input",
        [au.b, "adf", str(exe), "-o", str(exe)],
        exe,
        {5},
        am / "signal",
    )
    refuses(
        "failure.build198x-adf refuses its own input",
        [au.adf, "master", str(exe), "-o", str(exe)],
        exe,
        {5},
        am / "signal",
    )

    # Missing input and an unknown flag: non-zero, nothing written.
    for name, args in {
        "tape": [
            au.b,
            "tape",
            "--machine",
            "sinclair-zx-spectrum",
            "--code",
            "missing.bin",
            "--load-address",
            "32768",
            "-o",
            "m.tap",
        ],
        "image": [
            au.b,
            "image",
            "missing.png",
            "--machine",
            "sinclair-zx-spectrum",
            "--format",
            "scr",
            "-o",
            "m.scr",
        ],
        "basic": [
            au.b,
            "basic",
            "missing.bas",
            "--machine",
            "commodore-c64",
            "-o",
            "m.prg",
        ],
        "adf": [au.b, "adf", "missing", "-o", "m.adf"],
        "build198x-adf": [au.adf, "master", "missing", "-o", "m2.adf"],
    }.items():
        done = au.run(args, cwd=o)
        written = [p.name for p in o.glob("m*.*") if p.is_file()]
        au.record(
            f"failure.{name} missing input",
            done.returncode != 0 and not written,
            f"exit {done.returncode}; {done.stderr.strip()[:160]}",
        )
    for name, args in {
        "tape": [au.b, "tape", "--bogus"],
        "image": [au.b, "image", "--bogus"],
        "basic": [au.b, "basic", "--bogus"],
        "adf": [au.b, "adf", "master", "--bogus"],
        "build198x-adf": [au.adf, "master", "--bogus"],
    }.items():
        done = au.run(args, cwd=o)
        au.record(
            f"failure.{name} unknown flag",
            done.returncode == 2,
            f"exit {done.returncode}",
        )

    # Paths with spaces (and native separators): same bytes as the plain run.
    spaced = o / "with space" / "dir two"
    spaced.mkdir(parents=True)
    shutil.copyfile(sp / "storm.bin", spaced / "storm code.bin")
    out = spaced / "meteor storm.tap"
    done = au.run(
        [
            au.b,
            "tape",
            "--machine",
            "sinclair-zx-spectrum",
            "--code",
            str(spaced / "storm code.bin"),
            "--load-address",
            "32768",
            "--screen",
            str(au.out / "spectrum" / "screen.scr"),
            "--basic",
            str(sp / "loader.bas"),
            "--name",
            "meteor",
            "--code-name",
            "storm",
            "-o",
            str(out),
        ]
    )
    plain = au.out / "spectrum" / "meteor-storm.tap"
    au.record(
        "failure.paths with spaces give the same tape",
        done.returncode == 0
        and out.is_file()
        and plain.is_file()
        and out.read_bytes() == plain.read_bytes(),
        f"exit {done.returncode}",
    )

    leftovers = sorted(p.name for p in o.rglob(".*tmp*"))
    au.record(
        "failure.no temporary files left behind", not leftovers, ", ".join(leftovers)
    )


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--tools", type=Path, required=True)
    parser.add_argument("--inputs", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--target", required=True)
    a = parser.parse_args()
    a.out.mkdir(parents=True, exist_ok=False)
    au = Audit(a.tools.resolve(), a.inputs.resolve(), a.out.resolve(), a.target)
    versions = {
        name: au.run([path, "--version"]).stdout.strip()
        for name, path in (("build198x", au.b), ("build198x-adf", au.adf))
    }
    for step in (spectrum, amiga, basic, failure_handling):
        try:
            step(au)
        except Exception as error:  # noqa: BLE001 - a crashed step is recorded so the report still exists
            au.record(f"{step.__name__}.ran", False, repr(error))
    report = {
        "target": a.target,
        "versions": versions,
        "results": au.results,
        "artifacts": au.artifacts,
    }
    (a.out / "report.json").write_text(json.dumps(report, indent=2) + "\n")
    counts = {
        k: sum(r["outcome"] == k for r in au.results)
        for k in ("passed", "failed", "skipped")
    }
    print(f"{a.target}: {counts}")
    for r in au.results:
        if r["outcome"] != "passed":
            print(f"  {r['outcome'].upper()} {r['check']}: {r['detail']}")


if __name__ == "__main__":
    sys.exit(main())
