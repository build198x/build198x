#!/usr/bin/env python3
"""Gather and assemble the #65 audit inputs once, for every host to share.

Assembly is Asm198x's job, so the assembled bytes are made here with one
pinned assembler and checked against `expected-inputs.json`. Every host then
builds from the same bytes, and a difference between hosts is Build198x's.

usage: prepare_inputs.py --code-samples DIR --asm PATH --out DIR
"""

import argparse
import hashlib
import json
import posixpath
import re
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
METEOR = Path("sinclair-zx-spectrum/assembly/meteor-storm/checkpoints/loading-screen")
SIGNAL = Path("commodore-amiga/assembly/signal/unit-16")

# Mirrors code-samples scripts/check-basic.sh at the pinned commit: listings
# that fail lint on purpose, because the lesson shows the machine refusing them.
LINT_EXCLUDE = {
    "sinclair-zx-spectrum/basic/meet-basic/unit-04/steps/step-03.bas",
    "commodore-64/basic/meet-c64-basic/unit-04/steps/step-02.bas",
}
LINT_EXTRA = {
    "sinclair-zx-spectrum": [
        "_capture/crash-live/typein-198x.bas",
        "_capture/crash-live/typein-rosette.bas",
        "_capture/crash-live/welcome.bas",
    ],
    "commodore-c64": ["_capture/crash-live/typein-198x-c64.bas"],
}
LINT_GLOB = {
    "sinclair-zx-spectrum": "sinclair-zx-spectrum/*.bas",
    "commodore-c64": "commodore-64/*.bas",
}
RULE = re.compile(r"^(\S+\.(?:tap|prg)): (\S+\.bas)\s*$")
MACHINE = re.compile(r"--machine (\S+)")


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(args: list[str], cwd: Path) -> None:
    result = subprocess.run(args, cwd=cwd, capture_output=True, text=True, check=False)
    if result.returncode != 0:
        sys.exit(f"{' '.join(args)} failed in {cwd}:\n{result.stdout}{result.stderr}")


def git_files(repo: Path, *patterns: str) -> list[str]:
    out = subprocess.run(
        ["git", "ls-files", "--", *patterns],
        cwd=repo,
        capture_output=True,
        text=True,
        check=True,
    )
    return [line for line in out.stdout.splitlines() if line]


def foundations_spectrum(repo: Path) -> list[str]:
    found = []
    for manifest in sorted(repo.glob("foundations/**/capture/manifest.json")):
        data = json.loads(manifest.read_text())
        if data.get("machine") == "sinclair-zx-spectrum":
            for capture in data["captures"]:
                found.append(
                    (manifest.parent.parent / capture["program"])
                    .relative_to(repo)
                    .as_posix()
                )
    return found


def basic_corpus(repo: Path, out: Path) -> dict:
    lint = {}
    for machine, pattern in LINT_GLOB.items():
        files = [
            f
            for f in git_files(repo, pattern, *LINT_EXTRA[machine])
            if f not in LINT_EXCLUDE
        ]
        if machine == "sinclair-zx-spectrum":
            files += foundations_spectrum(repo)
        lint[machine] = sorted(set(files))
    units = []
    for makefile in git_files(repo, "*/basic/*/unit-*/Makefile"):
        text = (repo / makefile).read_text()
        rule = next((m for m in map(RULE.match, text.splitlines()) if m), None)
        machine = MACHINE.search(text)
        if not rule or not machine:
            sys.exit(f"{makefile}: no `<out>: <in>.bas` rule with --machine")
        # Normalise `unit/../../other/x.bas`: macOS and Linux resolve `..`
        # through real folders, and a unit folder holding only a Makefile is
        # not copied (artifacts drop empty folders), while Windows resolves it
        # by text. make reads the same file from inside the real unit folder.
        folder = Path(makefile).parent
        units.append(
            {
                "source": posixpath.normpath((folder / rule.group(2)).as_posix()),
                "output": (folder / rule.group(1)).as_posix(),
                "machine": machine.group(1),
            }
        )
    for name in {f for files in lint.values() for f in files} | {
        u["source"] for u in units
    }:
        target = out / "basic" / "src" / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(repo / name, target)
    return {"lint": lint, "units": units}


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--code-samples", type=Path, required=True)
    parser.add_argument("--asm", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    a = parser.parse_args()
    repo, asm, out = a.code_samples.resolve(), str(a.asm.resolve()), a.out.resolve()
    expected = json.loads((HERE / "expected-inputs.json").read_text())

    spectrum, amiga = out / "spectrum", out / "amiga"
    for folder in (spectrum / "ref", amiga / "ref"):
        folder.mkdir(parents=True, exist_ok=True)
    meteor = repo / METEOR
    for name in ("loading-screen.png", "loader.bas"):
        shutil.copyfile(meteor / name, spectrum / name)
    shutil.copyfile(meteor / "meteor-storm.scr", spectrum / "ref" / "meteor-storm.scr")
    shutil.copyfile(repo / SIGNAL / "signal.adf", amiga / "ref" / "signal.adf")

    # The CODE and the executable, plus the two tape blocks unit 36's recipe
    # takes from the assembler, so a host can rebuild the recipe tape.
    run(
        [
            asm,
            "--dialect",
            "pasmonext",
            "--cpu",
            "z80",
            "meteor-storm.asm",
            "-o",
            str(spectrum / "storm.bin"),
        ],
        meteor,
    )
    # asm198x names a TAP header after the -o argument as written, so run from
    # the output folder with a bare name, as unit 36's Makefile does.
    for source, name in (("screen.asm", "screen"), ("meteor-storm.asm", "storm")):
        run(
            [
                asm,
                "--dialect",
                "pasmonext",
                "--cpu",
                "z80",
                "--tap",
                str(meteor / source),
                "-o",
                name,
            ],
            spectrum / "ref",
        )
    run(
        [asm, "--dialect", "vasm", "--exe", "signal.asm", "-o", str(amiga / "signal")],
        repo / SIGNAL,
    )

    hashes = {
        "spectrum/storm.bin": sha256(spectrum / "storm.bin"),
        "amiga/signal": sha256(amiga / "signal"),
        "spectrum/ref/meteor-storm.scr": sha256(spectrum / "ref" / "meteor-storm.scr"),
        "amiga/ref/signal.adf": sha256(amiga / "ref" / "signal.adf"),
    }
    wrong = {k: v for k, v in hashes.items() if expected["sha256"].get(k) != v}
    if wrong:
        sys.exit(
            f"inputs differ from expected-inputs.json: {json.dumps(wrong, indent=2)}"
        )

    corpus = basic_corpus(repo, out)
    (out / "basic" / "corpus.json").write_text(json.dumps(corpus, indent=2) + "\n")
    manifest = {
        "code_samples_commit": subprocess.run(
            ["git", "rev-parse", "HEAD"],
            cwd=repo,
            capture_output=True,
            text=True,
            check=True,
        ).stdout.strip(),
        "assembler": " ".join(
            subprocess.run(
                [asm, "--version"], capture_output=True, text=True, check=False
            ).stdout.split()
            + subprocess.run(
                [asm, "--version"], capture_output=True, text=True, check=False
            ).stderr.split()
        ),
        "sha256": hashes,
        "basic": {machine: len(files) for machine, files in corpus["lint"].items()}
        | {"units": len(corpus["units"])},
    }
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    print(json.dumps(manifest, indent=2))


if __name__ == "__main__":
    main()
