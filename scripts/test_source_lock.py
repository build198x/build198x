#!/usr/bin/env python3
"""Rejection controls for producer locks, artifact receipts and publication gates."""

from __future__ import annotations

import copy
import io
import json
import re
import struct
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import unittest
import zipfile
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest import mock

from generate_release_workflow import (
    BUILD,
    BUILD_STEP,
    CREATE_FLAGS,
    GUARDED_BUILD,
    LATEST_CREATE_FLAGS,
    LATEST_ENV,
    PERMISSIVE,
    RECOVERY_RUNNER,
    REQUIRED,
    RUNNER,
    SIGNED_BUILD_STEP,
    original_installs,
    transform,
)
from release_dispatch import REPLACEMENTS
from source_lock import (
    PACKAGES,
    RECEIPT_SCHEMA,
    SIGNING_SECRETS,
    TARGETS,
    archive_records,
    build,
    check_formulae,
    check_signature,
    guarded_command,
    native_target,
    package_set,
    read_executable,
    receipt_name,
    sha,
    sign_archives,
    signing_mode,
    source_identity,
    verify,
    verify_receipt,
)

ROOT = Path(__file__).resolve().parent.parent
SIGNED = b"#fixture-signature"


def fake_signer(path: Path, mode: str) -> None:
    """Stands in for codesign: changes the bytes but keeps the Mach-O header."""
    path.write_bytes(path.read_bytes() + SIGNED + mode.encode())


def accept_signature(executable: bytes, mode: str) -> None:
    if not executable.endswith(SIGNED + mode.encode()):
        raise ValueError("fixture signature missing")


def plan_for(target: str, packages: tuple[str, ...] = PACKAGES) -> dict[str, Any]:
    extension = "zip" if target.endswith("msvc") else "tar.xz"
    archives = {name: f"{name}-{target}.{extension}" for name in packages}
    return {
        "releases": [
            {"app_name": name, "app_version": "1.0.0", "artifacts": [archive]}
            for name, archive in archives.items()
        ],
        "artifacts": {
            archive: {"target_triples": [target], "checksum": archive + ".sha256"}
            for archive in archives.values()
        },
    }


def write_archives(dist: Path, target: str, plan: dict[str, Any]) -> None:
    dist.mkdir(exist_ok=True)
    if target.endswith("msvc"):
        binary = bytearray(96)
        binary[:2] = b"MZ"
        struct.pack_into("<I", binary, 0x3C, 64)
        binary[64:68] = b"PE\0\0"
        struct.pack_into("<H", binary, 68, 0x8664)
    elif target.endswith("darwin"):
        binary = bytearray.fromhex("cffaedfe") + bytearray(28)
        struct.pack_into(
            "<I", binary, 4, 0x100000C if target.startswith("aarch64") else 0x1000007
        )
    else:
        binary = bytearray.fromhex("7f454c460201") + bytearray(58)
        struct.pack_into("<H", binary, 18, 183 if target.startswith("aarch64") else 62)
    for release in plan["releases"]:
        name = release["app_name"]
        path = dist / release["artifacts"][0]
        if target.endswith("msvc"):
            with zipfile.ZipFile(path, "w") as archive:
                archive.writestr(name + ".exe", binary)
        else:
            with tarfile.open(path, "w:xz") as archive:
                member = tarfile.TarInfo(f"{name}-{target}/{name}")
                member.size = len(binary)
                archive.addfile(member, io.BytesIO(binary))
        path.with_name(path.name + ".sha256").write_text(
            f"{sha(path.read_bytes())}  {path.name}\n"
        )


class ProducerTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory(prefix="build198x-lock-control-")
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.git("init", "--quiet")
        (self.root / "Cargo.lock").write_bytes(
            b'version = 4\n[[package]]\nname="fixture"\nversion="1.0.0"\n'
        )
        self.git("add", "Cargo.lock")
        # A disposable fixture has no signer; ordinary commit hooks still run.
        self.git(
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "-m",
            "Fixture lock",
        )

    def git(self, *args: str) -> bytes:
        return subprocess.run(
            ["git", "-c", "core.fsmonitor=false", *args],
            cwd=self.root,
            capture_output=True,
            check=True,
            timeout=10,
        ).stdout

    def command(self, code: str) -> list[str]:
        return [sys.executable, "-c", code]

    def test_successful_command_preserves_committed_bytes(self) -> None:
        expected = source_identity(self.root)
        manifest = self.root / "manifest.json"
        actual = guarded_command(self.root, self.command("print('{}')"), manifest)
        self.assertEqual(actual, expected)
        self.assertEqual(json.loads(manifest.read_text()), {})
        self.assertEqual(
            actual["cargo_lock_sha256"], sha(self.git("show", "HEAD:Cargo.lock"))
        )

    def test_packaging_command_never_sees_signing_secrets(self) -> None:
        manifest = self.root / "manifest.json"
        planted = {name: "planted-" + name for name in SIGNING_SECRETS}
        with mock.patch.dict("os.environ", {**planted, "FIXTURE_KEPT": "kept"}):
            guarded_command(
                self.root,
                self.command("import json,os;print(json.dumps(dict(os.environ)))"),
                manifest,
            )
        seen = json.loads(manifest.read_text())
        self.assertEqual(seen.get("FIXTURE_KEPT"), "kept")
        for name, value in planted.items():
            self.assertNotIn(name, seen)
            self.assertNotIn(value, json.dumps(seen))

    def test_bad_lock_rejects_before_packaging(self) -> None:
        lock = self.root / "Cargo.lock"
        original = lock.read_bytes()
        for mutation in (b"wrong", b"", None):
            lock.write_bytes(original)
            if mutation is None:
                lock.unlink()
            else:
                lock.write_bytes(mutation)
            with (
                self.subTest(mutation=mutation),
                self.assertRaises((ValueError, OSError)),
            ):
                guarded_command(
                    self.root,
                    self.command("open('executed','w').write('yes')"),
                    self.root / "manifest.json",
                )
            self.assertFalse((self.root / "executed").exists())

    def test_bad_lock_during_successful_command_rejects(self) -> None:
        lock = self.root / "Cargo.lock"
        original = lock.read_bytes()
        for action in ("p.write_text('wrong')", "p.write_text('')", "p.unlink()"):
            lock.write_bytes(original)
            with self.subTest(action=action), self.assertRaises((ValueError, OSError)):
                guarded_command(
                    self.root,
                    self.command(
                        "from pathlib import Path;p=Path('Cargo.lock');"
                        + action
                        + ";print('{}')"
                    ),
                    self.root / "manifest.json",
                )

    def test_failed_command_rejects(self) -> None:
        with self.assertRaises(subprocess.CalledProcessError):
            guarded_command(
                self.root,
                self.command("raise SystemExit(9)"),
                self.root / "manifest.json",
            )

    def test_missing_committed_lock_rejects(self) -> None:
        self.git("rm", "Cargo.lock")
        self.git(
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "-m",
            "Remove fixture lock",
        )
        (self.root / "Cargo.lock").write_text("an untracked replacement")
        with self.assertRaises(subprocess.CalledProcessError):
            source_identity(self.root)

    def test_real_native_archive_receipts_cover_both_packages(self) -> None:
        target = native_target()
        plan = plan_for(target)
        dist = self.root / "distrib"
        write_archives(dist, target, plan)
        (self.root / "input.json").write_text(json.dumps(plan))
        manifest = self.root / "manifest.json"
        argv = self.command(
            "from pathlib import Path;print(Path('input.json').read_text())"
        )
        before = {
            name: sha((dist / f"{name}-{target}.tar.xz").read_bytes())
            for name in PACKAGES
            if not target.endswith("msvc")
        }
        receipts = build(self.root, target, manifest, dist, argv, fake_signer)
        self.assertEqual(len(receipts), 2)
        if target.endswith("apple-darwin"):
            plan_after = json.loads(manifest.read_text())
            for name in PACKAGES:
                archive = f"{name}-{target}.tar.xz"
                now = sha((dist / archive).read_bytes())
                self.assertNotEqual(now, before[name])
                self.assertEqual(
                    plan_after["artifacts"][archive]["checksums"]["sha256"], now
                )
            self.assertEqual({r["executable_signature"] for r in receipts}, {"adhoc"})
        else:
            self.assertEqual({r["executable_signature"] for r in receipts}, {"none"})
        report = verify(
            self.root, target, manifest, dist, signature_check=accept_signature
        )
        self.assertTrue(report["verified"])
        self.assertEqual({r["package"] for r in report["receipts"]}, set(PACKAGES))
        with self.assertRaisesRegex(ValueError, "stale"):
            build(self.root, target, manifest, dist, argv)
        last = dist / receipt_name(PACKAGES[-1], target)
        original = last.read_text()
        last.unlink()
        with self.assertRaises(FileNotFoundError):
            verify(self.root, target, manifest, dist, signature_check=accept_signature)
        changed = json.loads(original)
        changed["archive_sha256"] = "0" * 64
        last.write_text(json.dumps(changed))
        with self.assertRaisesRegex(ValueError, "archive_sha256 differs"):
            verify(self.root, target, manifest, dist, signature_check=accept_signature)

    def test_every_receipt_identity_must_match_observations(self) -> None:
        source = source_identity(self.root)
        artifact = {
            "package": PACKAGES[0],
            "version": "1.0.0",
            "target": "aarch64-apple-darwin",
            "archive": "archive.tar.xz",
            "archive_sha256": sha(b"archive"),
            "executable_sha256": sha(b"executable"),
        }
        receipt = {
            "schema_version": RECEIPT_SCHEMA,
            "kind": "producer-source-lock",
            "signed": False,
            "executable_signature": "adhoc",
            "compiled_dependency_graph": "unknown",
            "source_commit": source["commit"],
            **{
                key: source["cargo_lock_sha256"]
                for key in (
                    "committed_lock_sha256",
                    "before_lock_sha256",
                    "after_lock_sha256",
                )
            },
            **artifact,
            "build": {"job": "producer", "run_id": "123", "run_attempt": "2"},
        }
        env = {"GITHUB_RUN_ID": "123", "GITHUB_RUN_ATTEMPT": "2"}
        verify_receipt(json.loads(json.dumps(receipt)), artifact, source, env)
        for version in (True, False, 2.0, 1.5, "2", None, [], {}, 0, 1, 3):
            changed = json.loads(json.dumps({**receipt, "schema_version": version}))
            with (
                self.subTest(schema_version=version),
                self.assertRaisesRegex(ValueError, "receipt schema differs"),
            ):
                verify_receipt(changed, artifact, source, env)
        changed = json.loads(json.dumps(receipt))
        del changed["schema_version"]
        with self.assertRaisesRegex(ValueError, "receipt schema differs"):
            verify_receipt(changed, artifact, source, env)
        for key in receipt:
            for remove in (True, False):
                changed = copy.deepcopy(receipt)
                if remove:
                    del changed[key]
                else:
                    changed[key] = "wrong"
                with (
                    self.subTest(key=key, remove=remove),
                    self.assertRaises((ValueError, KeyError, TypeError)),
                ):
                    verify_receipt(changed, artifact, source, env)
        for key in ("job", "run_id", "run_attempt"):
            changed = copy.deepcopy(receipt)
            changed["build"][key] = ""
            with self.assertRaises(ValueError):
                verify_receipt(changed, artifact, source, env)
        for run in ("different", "124"):
            with self.assertRaisesRegex(ValueError, "producer run differs"):
                verify_receipt(receipt, artifact, source, {**env, "GITHUB_RUN_ID": run})
        # A retry keeps archives from an earlier attempt of the same run.
        for attempt in ("3", "10"):
            verify_receipt(
                receipt, artifact, source, {**env, "GITHUB_RUN_ATTEMPT": attempt}
            )
        with self.assertRaisesRegex(ValueError, "attempt is later"):
            verify_receipt(
                receipt, artifact, source, {**env, "GITHUB_RUN_ATTEMPT": "1"}
            )
        with self.assertRaisesRegex(ValueError, "producer attempt differs"):
            verify_receipt(receipt, artifact, source, {"GITHUB_RUN_ID": "123"})
        for attempt in ("0", "-1", "1.5", "local", "latest"):
            changed = copy.deepcopy(receipt)
            changed["build"]["run_attempt"] = attempt
            with (
                self.subTest(attempt=attempt),
                self.assertRaisesRegex(ValueError, "invalid producer attempt"),
            ):
                verify_receipt(changed, artifact, source, env)

    def test_all_target_archive_bytes_are_checked(self) -> None:
        for target in TARGETS:
            with self.subTest(target=target):
                dist = self.root / target
                plan = plan_for(target)
                write_archives(dist, target, plan)
                records = archive_records(plan, target, dist)
                self.assertEqual(len(records), 2)
                path = dist / records[0]["archive"]
                path.write_bytes(path.read_bytes() + b"corrupt")
                with self.assertRaisesRegex(ValueError, "SHA-256 differs"):
                    archive_records(plan, target, dist)

    def test_each_tag_and_empty_or_partial_plans(self) -> None:
        for target in TARGETS:
            for package in PACKAGES:
                self.assertEqual(
                    len(package_set(plan_for(target, (package,)), target)), 1
                )
            plan = plan_for(target)
            self.assertEqual(len(package_set(plan, target)), 2)
            for change in (
                "empty",
                "duplicate",
                "omitted",
                "wrong-target",
                "wrong-checksum",
            ):
                bad = copy.deepcopy(plan)
                if change == "empty":
                    bad["releases"] = []
                elif change == "duplicate":
                    bad["releases"].append(bad["releases"][0])
                elif change == "omitted":
                    bad["releases"][-1]["artifacts"] = []
                else:
                    item = bad["artifacts"][bad["releases"][0]["artifacts"][0]]
                    item[
                        "target_triples" if change == "wrong-target" else "checksum"
                    ] = ["wrong"] if change == "wrong-target" else "wrong"
                with (
                    self.subTest(target=target, change=change),
                    self.assertRaises(ValueError),
                ):
                    package_set(bad, target)

    def test_cli_failure_retains_a_failing_record(self) -> None:
        manifest = self.root / "manifest.json"
        manifest.write_text('{"releases":[]}')
        output = self.root / "result.json"
        result = subprocess.run(
            [
                sys.executable,
                str(ROOT / "scripts/source_lock.py"),
                "verify",
                native_target(),
                str(manifest),
                str(self.root),
                "--output",
                str(output),
            ],
            cwd=self.root,
            capture_output=True,
            timeout=10,
            check=False,
        )
        self.assertEqual(result.returncode, 1)
        self.assertFalse(json.loads(output.read_text())["verified"])


class WorkflowTests(unittest.TestCase):
    def test_retired_runner_recovery_preserves_other_hosts(self) -> None:
        text = (ROOT / ".github/workflows/build198x-release.yml").read_text()
        local = text.split("\n  build-local-artifacts:\n")[1].split(
            "\n  build-global-artifacts:"
        )[0]
        expression = re.search(r"^    runs-on: \$\{\{ (.*) \}\}$", local, re.MULTILINE)[
            1
        ]
        expression = (
            expression.replace("matrix.runner", "runner")
            .replace("&&", "and")
            .replace("||", "or")
        )
        for runner, expected in [
            ("macos-14", "macos-15"),
            ("macos-15", "macos-15"),
            ("ubuntu-22.04", "ubuntu-22.04"),
            ("ubuntu-22.04-arm", "ubuntu-22.04-arm"),
            ("windows-2022", "windows-2022"),
        ]:
            self.assertEqual(
                eval(expression, {"__builtins__": {}}, {"runner": runner}), expected
            )

    def test_full_generation_transform_and_drift(self) -> None:
        text = (ROOT / ".github/workflows/build198x-release.yml").read_text()
        original = (
            original_installs(text)
            .replace(LATEST_ENV, "")
            .replace(LATEST_CREATE_FLAGS, CREATE_FLAGS)
        )
        for old, new, _ in reversed(REPLACEMENTS):
            original = original.replace(new, old)
        original = (
            original.replace(REQUIRED, PERMISSIVE)
            .replace(RECOVERY_RUNNER, RUNNER)
            .replace(GUARDED_BUILD, BUILD)
            .replace(SIGNED_BUILD_STEP, BUILD_STEP)
            .replace(
                "      - uses: actions/setup-python@v6\n        with:\n          python-version: '3.13'\n",
                "",
            )
            .replace(
                "\n            target/distrib/*-${{ join(matrix.targets, ',') }}-source-lock.json",
                "",
            )
            .replace(
                "  custom-test-linux-packages:\n    needs:\n      - plan\n      - build-local-artifacts\n      - build-global-artifacts\n",
                "  custom-test-linux-packages:\n    needs:\n      - plan\n      - build-local-artifacts\n",
            )
        )
        self.assertEqual(transform(original), text)
        for bad in (
            text,
            original.replace(BUILD, "changed upstream build"),
            original.replace(RUNNER, "changed upstream runner"),
            original + PERMISSIVE,
        ):
            with self.assertRaises(ValueError):
                transform(bad)

    def test_only_macos_signing_runs_receive_the_credentials(self) -> None:
        def env_of(path: str, step: str) -> dict[str, str]:
            text = (ROOT / path).read_text()
            block = text.split(f"      - name: {step}\n")[1].split("        run: |")[0]
            return dict(
                re.findall(
                    r"^          ([A-Z0-9_]+): \$\{\{ (.*) \}\}$", block, re.MULTILINE
                )
            )

        def evaluate(expression: str, context: dict[str, Any]) -> Any:
            python = (
                re.sub(r"secrets\.(\w+)", r"'secret-\1'", expression)
                .replace("runner.os", "os_")
                .replace("needs.plan.outputs.publishing", "publishing")
                .replace("inputs.macos_signing", "requested")
                .replace("&&", "and")
                .replace("||", "or")
            )
            return eval(python, {"__builtins__": {}}, context)

        cases = [
            (
                ".github/workflows/build198x-release.yml",
                "Build artifacts",
                [{"publishing": p} for p in ("true", "false", "")],
                lambda c: c["publishing"] == "true",
            ),
            (
                ".github/workflows/test-linux-packages.yml",
                "Build packages for this native runner",
                [{"requested": r} for r in ("developer-id", "adhoc", "", None)],
                lambda c: c["requested"] == "developer-id",
            ),
        ]
        for path, step, contexts, signing in cases:
            env = env_of(path, step)
            self.assertEqual(
                set(env) - {"BUILD198X_MACOS_SIGNING"}, set(SIGNING_SECRETS), path
            )
            self.assertEqual((ROOT / path).read_text().count("secrets.MACOS_"), 2, path)
            for context in contexts:
                for os_ in ("macOS", "Linux", "Windows"):
                    full = {**context, "os_": os_}
                    expected = os_ == "macOS" and signing(full)
                    with self.subTest(path=path, context=full):
                        self.assertEqual(
                            evaluate(env["BUILD198X_MACOS_SIGNING"], full),
                            "developer-id" if expected else "adhoc",
                        )
                        for name in SIGNING_SECRETS:
                            self.assertEqual(
                                evaluate(env[name], full),
                                f"secret-{name}" if expected else "",
                            )

    def test_only_the_full_tool_takes_the_latest_badge(self) -> None:
        text = (ROOT / ".github/workflows/build198x-release.yml").read_text()
        expression = re.search(
            r'^          LATEST_FLAG: "\$\{\{ (.*) \}\}"$', text, re.MULTILINE
        )[1]
        python = (
            expression.replace("needs.plan.outputs.tag", "tag")
            .replace("startsWith", "starts_with")
            .replace("&&", "and")
            .replace("||", "or")
        )
        for tag, flag in [
            ("build198x-adf-v0.4.0", "--latest=false"),
            ("build198x-v0.4.0", ""),
            ("mediaspec198x-v0.2.0", ""),
        ]:
            with self.subTest(tag=tag):
                self.assertEqual(
                    eval(
                        python,
                        {"__builtins__": {}, "starts_with": str.startswith},
                        {"tag": tag},
                    ),
                    flag,
                )
        self.assertIn("$PRERELEASE_FLAG $LATEST_FLAG --title", text)

    def test_publication_requires_success_not_a_skip(self) -> None:
        text = (ROOT / ".github/workflows/build198x-release.yml").read_text()
        host = text.split("\n  host:\n")[1].split("\n  custom-test-linux-packages:")[0]
        self.assertIn("      - custom-test-linux-packages", host)
        expression = re.search(r"^    if: \$\{\{ (.*) \}\}$", host, re.MULTILINE)[1]
        expression = (
            re.sub(r"needs\.([\w-]+)", r'needs["\1"]', expression)
            .replace("&&", "and")
            .replace("||", "or")
        )
        for status in ("success", "failure", "skipped", "cancelled", "", None):
            needs = {
                "plan": SimpleNamespace(
                    result="success", outputs=SimpleNamespace(publishing="true")
                ),
                "build-local-artifacts": SimpleNamespace(result="success"),
                "build-global-artifacts": SimpleNamespace(result="success"),
                "custom-test-linux-packages": SimpleNamespace(result=status),
            }
            self.assertEqual(
                eval(
                    expression,
                    {"__builtins__": {}, "needs": needs, "always": lambda: True},
                ),
                status == "success",
            )

    def test_matrix_matches_declared_hosts_and_keeps_linux_smoke(self) -> None:
        config = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"][
            "metadata"
        ]["dist"]
        text = (ROOT / ".github/workflows/test-linux-packages.yml").read_text()
        # The matrix picks a list by event: every target for a release or a
        # manual run, the Linux targets alone for pull requests and main.
        release, linux_only = (
            [entry["target"] for entry in json.loads(found)]
            for found in re.findall(r"'(\[\{.*\}\])'", text)
        )
        self.assertIn(
            "fromJSON((inputs.plan || github.event_name == 'workflow_dispatch')", text
        )
        self.assertEqual(sorted(release), sorted(TARGETS))
        self.assertEqual(
            sorted(linux_only),
            sorted(target for target in TARGETS if target.endswith("-linux-gnu")),
        )
        self.assertEqual(sorted(config["targets"]), sorted(TARGETS))
        self.assertIn('python scripts/source_lock.py build "$PACKAGE_TARGET"', text)
        self.assertIn('python scripts/source_lock.py verify "$PACKAGE_TARGET"', text)
        smoke = text.split("      - name: Install generated formulae and check output")[
            1
        ]
        self.assertIn("if: runner.os == 'Linux'", smoke)
        self.assertIn("python3 scripts/test-linux-packages.py", smoke)


class SigningTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory(prefix="build198x-sign-control-")
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)

    def test_signing_mode_is_adhoc_on_macos_and_none_elsewhere(self) -> None:
        for target in TARGETS:
            with self.subTest(target=target):
                expected = "adhoc" if target.endswith("apple-darwin") else "none"
                self.assertEqual(signing_mode(target, {}), expected)
        complete = {name: "set" for name in SIGNING_SECRETS}
        developer = {"BUILD198X_MACOS_SIGNING": "developer-id"}
        self.assertEqual(
            signing_mode("aarch64-apple-darwin", {**developer, **complete}),
            "developer-id",
        )
        self.assertEqual(
            signing_mode("x86_64-unknown-linux-gnu", {**developer, **complete}), "none"
        )
        for name in SIGNING_SECRETS:
            for missing in ({}, {name: ""}, {name: "  "}):
                partial = {k: v for k, v in complete.items() if k != name}
                with (
                    self.subTest(secret=name, missing=missing),
                    self.assertRaisesRegex(
                        ValueError, f"missing signing secret {name}"
                    ),
                ):
                    signing_mode(
                        "aarch64-apple-darwin", {**developer, **partial, **missing}
                    )
        with self.assertRaisesRegex(ValueError, "unknown macOS signing mode"):
            signing_mode(
                "aarch64-apple-darwin", {"BUILD198X_MACOS_SIGNING": "anything"}
            )

    def test_signing_repacks_and_moves_every_checksum(self) -> None:
        for target in ["aarch64-apple-darwin"]:
            with self.subTest(target=target):
                dist = self.root / target
                plan = plan_for(target)
                write_archives(dist, target, plan)
                # A second member must survive the repack untouched.
                archive = dist / plan["releases"][0]["artifacts"][0]
                with tarfile.open(archive) as source:
                    entries = [
                        (m, source.extractfile(m).read()) for m in source.getmembers()
                    ]
                with tarfile.open(archive, "w:xz") as rebuilt:
                    for info, data in entries:
                        rebuilt.addfile(info, io.BytesIO(data))
                    extra = tarfile.TarInfo(f"{PACKAGES[0]}-{target}/README.md")
                    extra.size = 6
                    rebuilt.addfile(extra, io.BytesIO(b"hello\n"))
                archive.with_name(archive.name + ".sha256").write_text(
                    f"{sha(archive.read_bytes())} *{archive.name}\n"
                )
                manifest = self.root / f"{target}.json"
                manifest.write_text(json.dumps(plan))
                sign_archives(manifest, target, dist, "adhoc", fake_signer)
                after = json.loads(manifest.read_text())
                for spec in after["artifacts"]:
                    raw = (dist / spec).read_bytes()
                    self.assertEqual(
                        after["artifacts"][spec]["checksums"]["sha256"], sha(raw)
                    )
                    line = (dist / (spec + ".sha256")).read_text().split()
                    self.assertEqual(line[0], sha(raw))
                    package = spec.split(f"-{target}")[0]
                    self.assertTrue(
                        read_executable(raw, package, target).endswith(
                            SIGNED + b"adhoc"
                        )
                    )
                with tarfile.open(archive) as signed:
                    readme = signed.extractfile(f"{PACKAGES[0]}-{target}/README.md")
                    self.assertEqual(readme.read(), b"hello\n")
                self.assertEqual(len(archive_records(after, target, dist)), 2)

    def test_signing_refuses_a_stale_checksum(self) -> None:
        target = "aarch64-apple-darwin"
        dist = self.root / "stale"
        plan = plan_for(target)
        write_archives(dist, target, plan)
        archive = dist / plan["releases"][0]["artifacts"][0]
        archive.with_name(archive.name + ".sha256").write_text(
            f"{'0' * 64}  {archive.name}\n"
        )
        manifest = self.root / "stale.json"
        manifest.write_text(json.dumps(plan))
        with self.assertRaisesRegex(ValueError, "archive SHA-256 differs"):
            sign_archives(manifest, target, dist, "adhoc", fake_signer)

    def test_formulae_and_sums_must_name_the_real_archives(self) -> None:
        target = "aarch64-apple-darwin"
        dist = self.root / "formulae"
        plan = plan_for(target)
        write_archives(dist, target, plan)

        def write(formula_sha: dict[str, str], sums: dict[str, str]) -> None:
            for name in PACKAGES:
                archive = f"{name}-{target}.tar.xz"
                (dist / f"{name}.rb").write_text(
                    f'class Fixture < Formula\n  url "https://example.invalid/{archive}"\n'
                    f'  sha256 "{formula_sha[archive]}"\nend\n'
                )
            # dist's own sha256.sum has blank lines; the check must cope.
            (dist / "sha256.sum").write_text(
                "\n"
                + "".join(f"{value}  {archive}\n\n" for archive, value in sums.items())
            )

        real = {a: sha((dist / a).read_bytes()) for a in plan["artifacts"]}
        write(real, real)
        check_formulae(plan, target, dist)
        stale = {a: "0" * 64 for a in real}
        write(stale, real)
        with self.assertRaisesRegex(ValueError, "formula SHA-256 differs"):
            check_formulae(plan, target, dist)
        write(real, stale)
        with self.assertRaisesRegex(ValueError, "sha256.sum differs"):
            check_formulae(plan, target, dist)

    def test_windows_needs_sums_but_no_formula_entry(self) -> None:
        # Homebrew has no Windows build, so dist's formulae never name the zip.
        target = "x86_64-pc-windows-msvc"
        dist = self.root / "windows"
        plan = plan_for(target)
        write_archives(dist, target, plan)
        for name in PACKAGES:
            (dist / f"{name}.rb").write_text(
                f'class Fixture < Formula\n  url "https://example.invalid/{name}-x86_64-unknown-linux-gnu.tar.xz"\n'
                f'  sha256 "{"0" * 64}"\nend\n'
            )
        real = {a: sha((dist / a).read_bytes()) for a in plan["artifacts"]}
        (dist / "sha256.sum").write_text(
            "".join(f"{value}  {archive}\n" for archive, value in real.items())
        )
        check_formulae(plan, target, dist)
        (dist / "sha256.sum").write_text(
            "".join(f"{'0' * 64}  {archive}\n" for archive in real)
        )
        with self.assertRaisesRegex(ValueError, "sha256.sum differs"):
            check_formulae(plan, target, dist)

    @unittest.skipUnless(sys.platform == "darwin", "codesign and spctl are macOS tools")
    def test_gatekeeper_rejects_adhoc_and_the_check_says_so(self) -> None:
        binary = self.root / "true"
        binary.write_bytes(Path("/usr/bin/true").read_bytes())
        subprocess.run(
            ["codesign", "--force", "--sign", "-", str(binary)],
            check=True,
            capture_output=True,
            timeout=60,
        )
        check_signature(binary.read_bytes(), "adhoc")
        with self.assertRaisesRegex(ValueError, "did not accept it as notarised"):
            check_signature(binary.read_bytes(), "developer-id")

    @unittest.skipUnless(sys.platform == "darwin", "codesign and spctl are macOS tools")
    def test_gatekeeper_acceptance_alone_is_not_notarisation(self) -> None:
        # Gatekeeper accepts Apple's own binaries ("source=Apple System"), which
        # are neither ad hoc nor notarised Developer ID, so both modes refuse.
        apple = Path("/bin/ls").read_bytes()
        with self.assertRaisesRegex(ValueError, "did not accept it as notarised"):
            check_signature(apple, "developer-id")
        with self.assertRaisesRegex(ValueError, "accepted an ad-hoc signature"):
            check_signature(apple, "adhoc")


if __name__ == "__main__":
    unittest.main()
