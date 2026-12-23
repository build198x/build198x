#!/usr/bin/env python3
"""Bind native package bytes to an unchanged committed producer Cargo.lock."""

from __future__ import annotations

import argparse
import base64
import contextlib
import copy
import hashlib
import io
import json
import os
import platform
import re
import secrets
import struct
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any

TARGETS = (
    "aarch64-apple-darwin",
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
)
PACKAGES = ("build198x", "build198x-adf")
RECEIPT_SCHEMA = 2
# How a macOS executable is signed: "developer-id" (signed and notarised) on
# release runs, "adhoc" everywhere else, which exercises the same repack path.
MACOS_SIGNING = ("adhoc", "developer-id")
# Developer ID credentials. Only the signing step reads them; the packaging
# command, and every build script it compiles and runs, never sees them.
SIGNING_SECRETS = (
    "MACOS_CERTIFICATE_P12",
    "MACOS_CERTIFICATE_PASSWORD",
    "APPLE_API_KEY_P8",
    "APPLE_API_KEY_ID",
    "APPLE_API_ISSUER_ID",
)
NOTARISED = "source=Notarized Developer ID"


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
        return {
            62: "x86_64-unknown-linux-gnu",
            183: "aarch64-unknown-linux-gnu",
        }[struct.unpack_from("<H", data, 18)[0]]
    if data[:4] == b"\xcf\xfa\xed\xfe":
        return {0x100000C: "aarch64-apple-darwin"}[struct.unpack_from("<I", data, 4)[0]]
    if data[:2] == b"MZ":
        offset = struct.unpack_from("<I", data, 0x3C)[0]
        require(data[offset : offset + 4] == b"PE\x00\x00", "invalid PE signature")
        require(
            struct.unpack_from("<H", data, offset + 4)[0] == 0x8664,
            "unsupported PE architecture",
        )
        return "x86_64-pc-windows-msvc"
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
    if mode == "developer-id":
        for name in SIGNING_SECRETS:
            require(bool(env.get(name, "").strip()), f"missing signing secret {name}")
    return mode


def tool(argv: list[str], what: str, timeout: int = 120) -> str:
    """Run an Apple tool. A failure names the step and the tool's own output,
    never the command line, which can carry a password."""
    try:
        done = subprocess.run(argv, capture_output=True, check=False, timeout=timeout)
    except subprocess.TimeoutExpired:
        raise ValueError(f"{what} timed out") from None
    output = (done.stdout + done.stderr).decode(errors="replace").strip()
    require(done.returncode == 0, f"{what} failed: {output[-2000:]}")
    return done.stdout.decode(errors="replace")


def codesign(path: Path, mode: str) -> None:
    require(mode == "adhoc", "Developer ID signing needs its keychain")
    tool(["codesign", "--force", "--sign", "-", str(path)], "ad-hoc signing")


Signer = Callable[[Path, str], None]


@contextlib.contextmanager
def developer_id(env: dict[str, str]) -> Iterator[Signer]:
    """Yield a signer that signs with the Developer ID Application identity
    (hardened runtime, secure timestamp) and notarises the result. The identity
    lives in a keychain made for this run and deleted afterwards."""
    with tempfile.TemporaryDirectory(prefix="build198x-identity-") as scratch:
        folder = Path(scratch)
        certificate = folder / "identity.p12"
        certificate.write_bytes(base64.b64decode(env["MACOS_CERTIFICATE_P12"]))
        api_key = folder / "notary.p8"
        api_key.write_bytes(base64.b64decode(env["APPLE_API_KEY_P8"]))
        keychain = folder / "signing.keychain-db"
        password = secrets.token_urlsafe(32)
        searched = [
            line.strip().strip('"')
            for line in tool(
                ["security", "list-keychains", "-d", "user"], "reading keychains"
            ).splitlines()
            if line.strip()
        ]
        tool(
            ["security", "create-keychain", "-p", password, str(keychain)],
            "creating the signing keychain",
        )
        try:
            tool(
                ["security", "set-keychain-settings", "-lut", "7200", str(keychain)],
                "setting the keychain timeout",
            )
            tool(
                ["security", "unlock-keychain", "-p", password, str(keychain)],
                "unlocking the signing keychain",
            )
            tool(
                [
                    "security",
                    "import",
                    str(certificate),
                    "-k",
                    str(keychain),
                    "-f",
                    "pkcs12",
                    "-P",
                    env["MACOS_CERTIFICATE_PASSWORD"],
                    "-T",
                    "/usr/bin/codesign",
                ],
                "importing the Developer ID certificate",
            )
            tool(
                [
                    "security",
                    "set-key-partition-list",
                    "-S",
                    "apple-tool:,apple:",
                    "-s",
                    "-k",
                    password,
                    str(keychain),
                ],
                "allowing codesign to use the key",
            )
            # codesign completes the certificate chain from the search list.
            tool(
                [
                    "security",
                    "list-keychains",
                    "-d",
                    "user",
                    "-s",
                    str(keychain),
                    *searched,
                ],
                "adding the signing keychain",
            )
            listed = tool(
                ["security", "find-identity", "-v", "-p", "codesigning", str(keychain)],
                "finding the signing identity",
            )
            identities = re.findall(
                r'^\s*\d+\) ([0-9A-F]{40}) "Developer ID Application: ',
                listed,
                re.MULTILINE,
            )
            require(
                len(identities) == 1,
                f"expected one valid Developer ID Application identity, found {len(identities)}",
            )
            identity = identities[0]
            print("Signing with a Developer ID Application identity", flush=True)

            def sign(path: Path, mode: str) -> None:
                require(mode == "developer-id", "this signer uses the Developer ID")
                tool(
                    [
                        "codesign",
                        "--force",
                        "--options",
                        "runtime",
                        "--timestamp",
                        "--keychain",
                        str(keychain),
                        "--sign",
                        identity,
                        str(path),
                    ],
                    "Developer ID signing",
                )
                notarise(path, api_key, env)

            yield sign
        finally:
            subprocess.run(
                ["security", "list-keychains", "-d", "user", "-s", *searched],
                capture_output=True,
                check=False,
                timeout=60,
            )
            subprocess.run(
                ["security", "delete-keychain", str(keychain)],
                capture_output=True,
                check=False,
                timeout=60,
            )


def notarise(path: Path, api_key: Path, env: dict[str, str]) -> None:
    """Submit one signed executable to Apple and require it to be accepted.
    Apple cannot staple a ticket to a bare executable, so Gatekeeper finds the
    ticket online when the binary first runs."""
    credentials = [
        "--key",
        str(api_key),
        "--key-id",
        env["APPLE_API_KEY_ID"],
        "--issuer",
        env["APPLE_API_ISSUER_ID"],
    ]
    with tempfile.TemporaryDirectory(prefix="build198x-notary-") as scratch:
        upload = Path(scratch) / (path.name + ".zip")
        tool(
            ["ditto", "-c", "-k", "--keepParent", str(path), str(upload)],
            "zipping for notarisation",
        )
        result = json.loads(
            tool(
                [
                    "xcrun",
                    "notarytool",
                    "submit",
                    str(upload),
                    *credentials,
                    "--wait",
                    "--timeout",
                    "45m",
                    "--output-format",
                    "json",
                ],
                "notarisation",
                timeout=50 * 60,
            )
        )
    submission, status = result.get("id", ""), result.get("status", "")
    print(f"Notarisation of {path.name}: {submission} {status}", flush=True)
    if status != "Accepted":
        log = ""
        if re.fullmatch(r"[0-9a-f-]{36}", submission):
            log = tool(
                ["xcrun", "notarytool", "log", submission, *credentials],
                "fetching the notarisation log",
            )
        raise ValueError(f"Apple did not accept {path.name} ({status}): {log[-4000:]}")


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
    signature as notarised and reject an ad-hoc one, so this check is seen to
    fail. `spctl --type execute` rejects every bare executable as "not an app",
    so Gatekeeper judges the signature itself (`--context
    context:primary-signature`), as it does for a downloaded command-line tool."""
    with tempfile.TemporaryDirectory(prefix="build198x-check-") as scratch:
        path = Path(scratch) / "executable"
        path.write_bytes(executable)
        path.chmod(0o755)
        tool(["codesign", "--verify", "--strict", str(path)], "codesign verification")
        gatekeeper = subprocess.run(
            [
                "spctl",
                "--assess",
                "--type",
                "open",
                "--context",
                "context:primary-signature",
                "-vv",
                str(path),
            ],
            capture_output=True,
            check=False,
            timeout=120,
        )
        verdict = (gatekeeper.stdout + gatekeeper.stderr).decode(errors="replace")
        notarised = gatekeeper.returncode == 0 and NOTARISED in verdict.splitlines()
        if mode == "developer-id":
            require(notarised, f"Gatekeeper did not accept it as notarised: {verdict}")
            details = subprocess.run(
                ["codesign", "--display", "--verbose=2", str(path)],
                capture_output=True,
                check=False,
                timeout=60,
            ).stderr.decode(errors="replace")
            require(
                re.search(
                    r"^CodeDirectory .*flags=\S*\(runtime\)", details, re.MULTILINE
                )
                is not None,
                "the hardened runtime is not enabled",
            )
        else:
            require(
                gatekeeper.returncode != 0,
                f"Gatekeeper accepted an ad-hoc signature: {verdict}",
            )


def check_formulae(plan: dict[str, Any], target: str, dist: Path) -> None:
    """sha256.sum must name each archive's real SHA-256, and so must the Homebrew
    formula for every target Homebrew installs (macOS and Linux, not Windows)."""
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
        if target.endswith("msvc"):
            continue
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
    verify_attempt(
        receipt["build"]["run_attempt"], env.get("GITHUB_RUN_ATTEMPT", "local")
    )


def verify_attempt(producer: str, current: str) -> None:
    """Accept an archive built by this attempt or an earlier one of the same run.

    Every attempt of a run builds the same commit, so a retry may keep the
    archives that finished. A later attempt than the current one cannot exist.
    """
    if current == "local":
        require(producer == current, "receipt producer attempt differs")
        return
    require(bool(re.fullmatch(r"[1-9][0-9]*", producer)), "invalid producer attempt")
    require(
        int(producer) <= int(current), "receipt producer attempt is later than this one"
    )


def guarded_command(root: Path, argv: list[str], manifest: Path) -> dict[str, str]:
    before = source_identity(root)
    require(bool(argv), "missing packaging command")
    manifest.parent.mkdir(parents=True, exist_ok=True)
    clean = {k: v for k, v in os.environ.items() if k not in SIGNING_SECRETS}
    with manifest.open("wb") as output:
        subprocess.run(
            argv, cwd=root, stdout=output, check=True, timeout=1200, env=clean
        )
    require(source_identity(root) == before, "source changed during packaging")
    return before


def build(
    root: Path,
    target: str,
    manifest: Path,
    dist: Path,
    argv: list[str],
    signer: Signer | None = None,
) -> list[dict[str, Any]]:
    require(native_target() == target, "packaging must use native host")
    for name in PACKAGES:
        require(
            not (dist / receipt_name(name, target)).exists(),
            "stale producer receipt exists",
        )
    mode = signing_mode(target, dict(os.environ))
    source = guarded_command(root, argv, manifest)
    if mode == "developer-id" and signer is None:
        with developer_id(dict(os.environ)) as identity:
            sign_archives(manifest, target, dist, mode, identity)
    elif mode != "none":
        sign_archives(manifest, target, dist, mode, signer or codesign)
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
