#!/usr/bin/env python3
"""Bind native package bytes to an unchanged committed producer Cargo.lock."""

from __future__ import annotations

import argparse
import copy
import hashlib
import io
import json
import os
import platform
import re
import struct
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from collections.abc import Callable
from pathlib import Path
from typing import Any

TARGETS = (
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
)
PACKAGES = ("build198x", "build198x-adf")
RECEIPT_SCHEMA = 2
# How a macOS executable is signed. Release runs will use "developer-id"
# (docs/plans/2026-11-30-macos-signing.md, step 2); until then every macOS
# package is re-signed ad hoc, which exercises the whole repack path.
MACOS_SIGNING = ("adhoc", "developer-id")


def require(condition: bool, reason: str) -> None:
    if not condition:
        raise ValueError(reason)


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def read_json(path: Path) -> Any:
    require(0 < path.stat().st_size <= 4 * 1024 * 1024, "invalid JSON record size")
    return json.loads(path.read_text())


def source_identity(root: Path) -> dict[str, str]:
    def git(*args: str) -> bytes:
        return subprocess.run(
            ["git", *args], cwd=root, capture_output=True, check=True, timeout=10
        ).stdout

    commit = git("rev-parse", "HEAD").decode().strip()
    require(bool(re.fullmatch(r"[a-f0-9]{40}", commit)), "invalid checkout commit")
    committed = git("show", f"{commit}:Cargo.lock")
    current = (root / "Cargo.lock").read_bytes()
    require(bool(committed.strip()) and bool(current.strip()), "empty producer lock")
    require(current == committed, "producer Cargo.lock differs from checkout commit")
    return {"commit": commit, "cargo_lock_sha256": sha(committed)}


def native_target() -> str:
    machine = platform.machine().lower()
    arch = {
        "arm64": "aarch64",
        "aarch64": "aarch64",
        "x86_64": "x86_64",
        "amd64": "x86_64",
    }.get(machine)
    suffix = {
        "darwin": "apple-darwin",
        "linux": "unknown-linux-gnu",
        "win32": "pc-windows-msvc",
    }.get(sys.platform)
    target = f"{arch}-{suffix}"
    require(target in TARGETS, "unsupported native host")
    return target


def package_set(plan: dict[str, Any], target: str) -> list[dict[str, str]]:
    require(target in TARGETS, "unsupported target")
    releases = plan["releases"]
    require(bool(releases), "empty release plan")
    result = []
    for release in releases:
        name = release["app_name"]
        require(name in PACKAGES, "unexpected release package")
        version = release["app_version"]
        require(
            bool(re.fullmatch(r"\d+\.\d+\.\d+(?:-[\w.-]+)?", version)),
            "invalid package version",
        )
        extension = "zip" if target.endswith("msvc") else "tar.xz"
        archive = f"{name}-{target}.{extension}"
        require(archive in release["artifacts"], f"plan omits {archive}")
        spec = plan["artifacts"][archive]
        require(spec["target_triples"] == [target], "planned target differs")
        require(spec["checksum"] == archive + ".sha256", "planned checksum differs")
        result.append(
            {"package": name, "version": version, "archive": archive, "target": target}
        )
    require(
        len({p["package"] for p in result}) == len(result), "duplicate release package"
    )
    return result


def binary_target(data: bytes) -> str:
    if data[:4] == b"\x7fELF" and data[4:6] == b"\x02\x01":
        return {62: TARGETS[2], 183: TARGETS[3]}[struct.unpack_from("<H", data, 18)[0]]
    if data[:4] == b"\xcf\xfa\xed\xfe":
        return {0x100000C: TARGETS[0], 0x1000007: TARGETS[1]}[
            struct.unpack_from("<I", data, 4)[0]
        ]
    if data[:2] == b"MZ":
        offset = struct.unpack_from("<I", data, 0x3C)[0]
        require(data[offset : offset + 4] == b"PE\x00\x00", "invalid PE signature")
        require(
            struct.unpack_from("<H", data, offset + 4)[0] == 0x8664,
            "unsupported PE architecture",
        )
        return TARGETS[4]
    raise ValueError("unknown executable architecture")


def executable_member(package: str, target: str) -> str:
    if target.endswith("msvc"):
        return package + ".exe"
    return f"{package}-{target}/{package}"


def read_executable(raw: bytes, package: str, target: str) -> bytes:
    member = executable_member(package, target)
    if target.endswith("msvc"):
        with zipfile.ZipFile(io.BytesIO(raw)) as archive:
            require(archive.namelist().count(member) == 1, "expected one executable")
            require(
                archive.getinfo(member).file_size <= 128 * 1024 * 1024,
                "oversized executable",
            )
            executable = archive.read(member)
    else:
        with tarfile.open(fileobj=io.BytesIO(raw)) as archive:
            members = [m for m in archive.getmembers() if m.name == member]
            require(
                len(members) == 1 and members[0].isfile(), "expected one executable"
            )
            require(members[0].size <= 128 * 1024 * 1024, "oversized executable")
            stream = archive.extractfile(members[0])
            require(stream is not None, "missing executable")
            executable = stream.read()
    require(binary_target(executable) == target, "executable architecture differs")
    return executable


def archive_records(
    plan: dict[str, Any], target: str, dist: Path
) -> list[dict[str, str]]:
    records = []
    for spec in package_set(plan, target):
        path = dist / spec["archive"]
        require(0 < path.stat().st_size <= 128 * 1024 * 1024, "invalid archive size")
        raw = path.read_bytes()
        checksum = (dist / (path.name + ".sha256")).read_text().split()
        require(
            len(checksum) == 2 and checksum[1].lstrip("*") == path.name,
            "checksum filename differs",
        )
        require(checksum[0] == sha(raw), "archive SHA-256 differs")
        executable = read_executable(raw, spec["package"], target)
        records.append(
            {**spec, "archive_sha256": sha(raw), "executable_sha256": sha(executable)}
        )
    return records


def signing_mode(target: str, env: dict[str, str]) -> str:
    """How this target's executables are signed: "none" off macOS."""
    if not target.endswith("apple-darwin"):
        return "none"
    mode = env.get("BUILD198X_MACOS_SIGNING", "adhoc")
    require(mode in MACOS_SIGNING, "unknown macOS signing mode")
    require(mode == "adhoc", "Developer ID signing is not set up yet")
    return mode


def codesign(path: Path, mode: str) -> None:
    require(mode == "adhoc", "Developer ID signing is not set up yet")
    subprocess.run(
        ["codesign", "--force", "--sign", "-", str(path)],
        check=True,
        capture_output=True,
        timeout=120,
    )


Signer = Callable[[Path, str], None]


def sign_archives(
    manifest: Path, target: str, dist: Path, mode: str, signer: Signer = codesign
) -> None:
    """Re-sign each macOS executable inside its archive, then repack the archive
    and update both its .sha256 file and the manifest's checksum. dist builds the
    Homebrew formula and sha256.sum from the manifest's checksums, so a stale one
    would publish a formula that rejects the signed archive."""
    plan = read_json(manifest)
    for spec in package_set(plan, target):
        path = dist / spec["archive"]
        member = executable_member(spec["package"], target)
        with tarfile.open(path) as source:
            entries = []
            for info in source.getmembers():
                stream = source.extractfile(info) if info.isfile() else None
                entries.append((info, stream.read() if stream else None))
            layout = source.format
        names = [info.name for info, _ in entries]
        require(names.count(member) == 1, "expected one executable")
        with tempfile.TemporaryDirectory(prefix="build198x-sign-") as scratch:
            executable = Path(scratch) / spec["package"]
            executable.write_bytes(
                next(d for i, d in entries if i.name == member) or b""
            )
            executable.chmod(0o755)
            signer(executable, mode)
            signed = executable.read_bytes()
        require(
            binary_target(signed) == target, "signed executable architecture differs"
        )
        output = io.BytesIO()
        with tarfile.open(fileobj=output, mode="w:xz", format=layout) as archive:
            for info, data in entries:
                if info.name == member:
                    info = copy.copy(info)
                    info.size, data = len(signed), signed
                archive.addfile(info, io.BytesIO(data) if data is not None else None)
        raw = output.getvalue()
        old = sha(path.read_bytes())
        path.write_bytes(raw)
        checksum = dist / (path.name + ".sha256")
        text = checksum.read_text()
        require(text.split()[0] == old, "archive SHA-256 differs")
        checksum.write_text(text.replace(old, sha(raw), 1))
        entry = plan["artifacts"][spec["archive"]]
        entry.setdefault("checksums", {})["sha256"] = sha(raw)
    manifest.write_text(json.dumps(plan) + "\n")


SignatureCheck = Callable[[bytes, str], None]


def check_signature(executable: bytes, mode: str) -> None:
    """codesign must accept the signature. Gatekeeper must accept a Developer ID
    signature and reject an ad-hoc one, so this check is seen to fail."""
    with tempfile.TemporaryDirectory(prefix="build198x-check-") as scratch:
        path = Path(scratch) / "executable"
        path.write_bytes(executable)
        path.chmod(0o755)
        subprocess.run(
            ["codesign", "--verify", "--strict", str(path)],
            check=True,
            capture_output=True,
            timeout=60,
        )
        gatekeeper = subprocess.run(
            ["spctl", "--assess", "--type", "execute", str(path)],
            capture_output=True,
            check=False,
            timeout=120,
        )
        accepted = gatekeeper.returncode == 0
        require(
            accepted == (mode == "developer-id"),
            f"Gatekeeper result unexpected for {mode}",
        )


def check_formulae(plan: dict[str, Any], target: str, dist: Path) -> None:
    """The Homebrew formulae and sha256.sum must name each archive's real SHA-256."""
    sums = [
        line for line in (dist / "sha256.sum").read_text().splitlines() if line.split()
    ]
    for spec in package_set(plan, target):
        actual = sha((dist / spec["archive"]).read_bytes())
        listed = [
            line.split()[0]
            for line in sums
            if line.split()[-1].lstrip("*") == spec["archive"]
        ]
        require(listed == [actual], f"sha256.sum differs for {spec['archive']}")
        formula = (dist / f"{spec['package']}.rb").read_text().splitlines()
        urls = [
            i
            for i, line in enumerate(formula)
            if spec["archive"] + '"' in line and "url" in line
        ]
        require(len(urls) == 1, f"formula names {spec['archive']} {len(urls)} times")
        found = re.search(r'sha256 "([0-9a-f]{64})"', formula[urls[0] + 1])
        require(
            found is not None and found.group(1) == actual,
            f"formula SHA-256 differs for {spec['archive']}",
        )


def receipt_name(package: str, target: str) -> str:
    return f"{package}-{target}-source-lock.json"


def verify_receipt(
    receipt: dict[str, Any],
    artifact: dict[str, str],
    source: dict[str, str],
    env: dict[str, str],
) -> None:
    require(
        type(receipt.get("schema_version")) is int
        and receipt["schema_version"] == RECEIPT_SCHEMA
        and receipt["kind"] == "producer-source-lock",
        "receipt schema differs",
    )
    require(
        receipt["signed"] is False
        and receipt["compiled_dependency_graph"] == "unknown",
        "receipt evidence scope differs",
    )
    expected = (
        MACOS_SIGNING if artifact["target"].endswith("apple-darwin") else ("none",)
    )
    require(
        receipt["executable_signature"] in expected, "receipt signature kind differs"
    )
    require(
        receipt["source_commit"] == source["commit"], "receipt source commit differs"
    )
    for key in ("committed_lock_sha256", "before_lock_sha256", "after_lock_sha256"):
        require(receipt[key] == source["cargo_lock_sha256"], f"receipt {key} differs")
    for key, value in artifact.items():
        require(receipt[key] == value, f"receipt {key} differs")
    for key in ("job", "run_id", "run_attempt"):
        require(
            isinstance(receipt["build"][key], str) and bool(receipt["build"][key]),
            f"missing producer {key}",
        )
    require(
        receipt["build"]["run_id"] == env.get("GITHUB_RUN_ID", "local"),
        "receipt producer run differs",
    )
    require(
        receipt["build"]["run_attempt"] == env.get("GITHUB_RUN_ATTEMPT", "local"),
        "receipt producer attempt differs",
    )


def guarded_command(root: Path, argv: list[str], manifest: Path) -> dict[str, str]:
    before = source_identity(root)
    require(bool(argv), "missing packaging command")
    manifest.parent.mkdir(parents=True, exist_ok=True)
    with manifest.open("wb") as output:
        subprocess.run(argv, cwd=root, stdout=output, check=True, timeout=1200)
    require(source_identity(root) == before, "source changed during packaging")
    return before


def build(
    root: Path,
    target: str,
    manifest: Path,
    dist: Path,
    argv: list[str],
    signer: Signer = codesign,
) -> list[dict[str, Any]]:
    require(native_target() == target, "packaging must use native host")
    for name in PACKAGES:
        require(
            not (dist / receipt_name(name, target)).exists(),
            "stale producer receipt exists",
        )
    mode = signing_mode(target, dict(os.environ))
    source = guarded_command(root, argv, manifest)
    if mode != "none":
        sign_archives(manifest, target, dist, mode, signer)
    receipts = []
    for artifact in archive_records(read_json(manifest), target, dist):
        receipt = {
            "schema_version": RECEIPT_SCHEMA,
            "kind": "producer-source-lock",
            "signed": False,
            "executable_signature": mode,
            "source_commit": source["commit"],
            "committed_lock_sha256": source["cargo_lock_sha256"],
            "before_lock_sha256": source["cargo_lock_sha256"],
            "after_lock_sha256": source["cargo_lock_sha256"],
            **artifact,
            "build": {
                "job": os.environ.get("GITHUB_JOB", "local"),
                "run_id": os.environ.get("GITHUB_RUN_ID", "local"),
                "run_attempt": os.environ.get("GITHUB_RUN_ATTEMPT", "local"),
            },
            "command": argv,
            "compiled_dependency_graph": "unknown",
        }
        verify_receipt(receipt, artifact, source, dict(os.environ))
        with (dist / receipt_name(artifact["package"], target)).open("x") as output:
            output.write(json.dumps(receipt, indent=2) + "\n")
        receipts.append(receipt)
    return receipts


def verify(
    root: Path,
    target: str,
    manifest: Path,
    dist: Path,
    formulae: bool = False,
    signature_check: SignatureCheck = check_signature,
) -> dict[str, Any]:
    require(native_target() == target, "verification must use native host")
    source = source_identity(root)
    plan = read_json(manifest)
    receipts = []
    for artifact in archive_records(plan, target, dist):
        receipt = read_json(dist / receipt_name(artifact["package"], target))
        verify_receipt(receipt, artifact, source, dict(os.environ))
        if receipt["executable_signature"] != "none":
            raw = (dist / artifact["archive"]).read_bytes()
            executable = read_executable(raw, artifact["package"], target)
            signature_check(executable, receipt["executable_signature"])
        receipts.append(receipt)
    require(bool(receipts), "zero artifacts verified")
    if formulae:
        check_formulae(plan, target, dist)
    return {
        "schema_version": RECEIPT_SCHEMA,
        "kind": "producer-source-lock-verification",
        "verified": True,
        "scope": "producer-source-lock",
        "source": source,
        "target": target,
        "receipts": receipts,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="operation", required=True)
    for operation in ("build", "verify"):
        command = sub.add_parser(operation)
        command.add_argument("target", choices=TARGETS)
        command.add_argument("manifest", type=Path)
        command.add_argument("dist", type=Path)
        if operation == "build":
            command.add_argument("command", nargs=argparse.REMAINDER)
        else:
            command.add_argument("--output", type=Path, required=True)
            command.add_argument(
                "--check-formulae",
                action="store_true",
                help="also require the Homebrew formulae and sha256.sum to match",
            )
    args = parser.parse_args()
    try:
        if args.operation == "build":
            argv = args.command[1:] if args.command[:1] == ["--"] else args.command
            build(
                Path.cwd(),
                args.target,
                args.manifest.resolve(),
                args.dist.resolve(),
                argv,
            )
        else:
            report = verify(
                Path.cwd(), args.target, args.manifest, args.dist, args.check_formulae
            )
            args.output.parent.mkdir(parents=True, exist_ok=True)
            args.output.write_text(json.dumps(report, indent=2) + "\n")
        return 0
    except (
        OSError,
        ValueError,
        KeyError,
        IndexError,
        TypeError,
        struct.error,
        subprocess.SubprocessError,
        tarfile.TarError,
        zipfile.BadZipFile,
    ) as exc:
        if args.operation == "verify":
            args.output.parent.mkdir(parents=True, exist_ok=True)
            args.output.write_text(
                json.dumps({"verified": False, "error": str(exc)}) + "\n"
            )
        print(str(exc), file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
