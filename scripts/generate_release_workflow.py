#!/usr/bin/env python3
"""Regenerate complete pinned cargo-dist CI with checked producer/publication guards."""

from __future__ import annotations

import argparse
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

from release_dispatch import add_dispatch
from source_lock import SIGNING_SECRETS

WORKFLOW = Path(".github/workflows/build198x-release.yml")
PERMISSIVE = "(needs.custom-test-linux-packages.result == 'skipped' || needs.custom-test-linux-packages.result == 'success')"
REQUIRED = "(needs.custom-test-linux-packages.result == 'success')"
BUILD = "          dist build ${{ needs.plan.outputs.tag-flag }} --print=linkage --output-format=json ${{ matrix.dist_args }} > dist-manifest.json"
GUARDED_BUILD = "          python scripts/source_lock.py build \"${{ join(matrix.targets, ',') }}\" dist-manifest.json target/distrib -- dist build ${{ needs.plan.outputs.tag-flag }} --print=linkage --output-format=json ${{ matrix.dist_args }}"
RUNNER = "    runs-on: ${{ matrix.runner }}"
BUILD_STEP = "      - name: Build artifacts\n        run: |\n"
# Release runs sign the macOS packages with the Developer ID and notarise them.
# Only a macOS release build is handed the credentials.
# GitHub's release-asset links can arrive already expired (HTTP 618,
# jwt:expired), so every dist install retries, each attempt starting again from
# the release URL for a fresh link. cargo-dist's own install command is kept.
RETRY_COMMENT = (
    "        # GitHub's release-asset links can arrive already expired (HTTP 618),\n"
    "        # so each attempt starts again from the release URL for a fresh link.\n"
)
UNIX_RETRY = """          for attempt in 1 2 3 4 5; do
            if bash -o pipefail -c "$INSTALL_DIST"; then
              exit 0
            fi
            echo "dist install attempt $attempt failed" >&2
            sleep $((attempt * 15))
          done
          exit 1
"""
WINDOWS_RETRY = """          for ($attempt = 1; $attempt -le 5; $attempt++) {
            try {
              Invoke-Expression $env:INSTALL_DIST
              exit 0
            } catch {
              Write-Warning "dist install attempt $attempt failed: $_"
            }
            Start-Sleep -Seconds (15 * $attempt)
          }
          exit 1
"""
PLAN_INSTALL = re.compile(
    r"      - name: Install dist\n"
    r"        # we specify bash to get pipefail; it guards against the `curl` command\n"
    r"        # failing\. otherwise `sh` won't catch that `curl` returned non-0\n"
    r"        shell: bash\n"
    r'        run: "(curl [^"\n]+ \| sh)"\n'
)
LOCAL_INSTALL = (
    "      - name: Install dist\n        run: ${{ matrix.install_dist.run }}\n"
)
RETRIED_LOCAL_INSTALL = (
    "      - name: Install dist\n"
    "        if: runner.os != 'Windows'\n" + RETRY_COMMENT + "        shell: bash\n"
    "        env:\n"
    "          INSTALL_DIST: ${{ matrix.install_dist.run }}\n"
    "        run: |\n" + UNIX_RETRY + "      - name: Install dist (Windows)\n"
    "        if: runner.os == 'Windows'\n" + RETRY_COMMENT + "        shell: pwsh\n"
    "        env:\n"
    "          INSTALL_DIST: ${{ matrix.install_dist.run }}\n"
    "        run: |\n" + WINDOWS_RETRY
)


def retried_plan_install(command: str) -> str:
    return (
        "      - name: Install dist\n" + RETRY_COMMENT + "        shell: bash\n"
        "        env:\n"
        f'          INSTALL_DIST: "{command}"\n'
        "        run: |\n" + UNIX_RETRY
    )


def original_installs(text: str) -> str:
    """The inverse of the install retries, so tests can rebuild the template."""
    command = re.search(
        r'^          INSTALL_DIST: "(curl [^"\n]+)"$', text, re.MULTILINE
    )
    if command is None:
        raise ValueError("missing retried plan install")
    return text.replace(
        retried_plan_install(command[1]),
        "      - name: Install dist\n"
        "        # we specify bash to get pipefail; it guards against the `curl` command\n"
        "        # failing. otherwise `sh` won't catch that `curl` returned non-0\n"
        "        shell: bash\n"
        f'        run: "{command[1]}"\n',
    ).replace(RETRIED_LOCAL_INSTALL, LOCAL_INSTALL)


# Each version publishes two GitHub Releases, and the last one created takes
# the "Latest" badge. The ADF-only tool opts out, so `releases/latest` (and
# the README's installer links through it) always means the full build198x.
PRERELEASE_ENV = (
    '          PRERELEASE_FLAG: "${{ fromJson(steps.host.outputs.manifest)'
    ".announcement_is_prerelease && '--prerelease' || '' }}\"\n"
)
LATEST_ENV = (
    "          LATEST_FLAG: \"${{ startsWith(needs.plan.outputs.tag, 'build198x-adf-')"
    " && '--latest=false' || '' }}\"\n"
)
CREATE_FLAGS = '$PRERELEASE_FLAG --title "$ANNOUNCEMENT_TITLE"'
LATEST_CREATE_FLAGS = '$PRERELEASE_FLAG $LATEST_FLAG --title "$ANNOUNCEMENT_TITLE"'

RELEASE_MACOS = "runner.os == 'macOS' && needs.plan.outputs.publishing == 'true'"
SIGNED_BUILD_STEP = (
    "      - name: Build artifacts\n        env:\n"
    f"          BUILD198X_MACOS_SIGNING: ${{{{ {RELEASE_MACOS} && 'developer-id' || 'adhoc' }}}}\n"
    + "".join(
        f"          {name}: ${{{{ {RELEASE_MACOS} && secrets.{name} || '' }}}}\n"
        for name in SIGNING_SECRETS
    )
    + "        run: |\n"
)
RECOVERY_RUNNER = (
    "    runs-on: ${{ matrix.runner == 'macos-14' && 'macos-15' || matrix.runner }}"
)


def transform(text: str) -> str:
    dependency = "  custom-test-linux-packages:\n    needs:\n      - plan\n      - build-local-artifacts\n"
    rust = "      - name: Install Rust non-interactively if not already installed"
    upload = "          name: artifacts-build-local-${{ join(matrix.targets, '_') }}\n          path: |\n            ${{ steps.cargo-dist.outputs.paths }}\n            ${{ env.BUILD_MANIFEST_NAME }}"
    for anchor in (
        PERMISSIVE,
        dependency,
        rust,
        upload,
        BUILD,
        RUNNER,
        BUILD_STEP,
        LOCAL_INSTALL,
        PRERELEASE_ENV,
        CREATE_FLAGS,
    ):
        if text.count(anchor) != 1:
            raise ValueError(
                "cargo-dist template changed; review producer/publication guards"
            )
    text = add_dispatch(
        text.replace(PERMISSIVE, REQUIRED)
        .replace(LOCAL_INSTALL, RETRIED_LOCAL_INSTALL)
        .replace(PRERELEASE_ENV, PRERELEASE_ENV + LATEST_ENV)
        .replace(CREATE_FLAGS, LATEST_CREATE_FLAGS)
        .replace(RUNNER, RECOVERY_RUNNER)
        .replace(dependency, dependency + "      - build-global-artifacts\n")
        .replace(BUILD, GUARDED_BUILD)
        .replace(BUILD_STEP, SIGNED_BUILD_STEP)
        .replace(
            rust,
            "      - uses: actions/setup-python@v6\n        with:\n          python-version: '3.13'\n"
            + rust,
        )
        .replace(
            upload,
            upload
            + "\n            target/distrib/*-${{ join(matrix.targets, ',') }}-source-lock.json",
        )
    )
    if len(PLAN_INSTALL.findall(text)) != 1:
        raise ValueError("cargo-dist template changed; review the dist install retry")
    return PLAN_INSTALL.sub(lambda m: retried_plan_install(m[1]), text)


def generate(root: Path, check: bool) -> None:
    files = (
        subprocess.run(
            [
                "git",
                "-c",
                "core.fsmonitor=false",
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-z",
            ],
            cwd=root,
            capture_output=True,
            check=True,
            timeout=10,
        )
        .stdout.decode()
        .split("\0")
    )
    with tempfile.TemporaryDirectory(prefix="build198x-release-generation-") as tmp:
        copy = Path(tmp)
        for name in set(files) - {""}:
            source = root / name
            if source.is_file() and not source.is_symlink():
                destination = copy / name
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(source, destination)
        cargo = copy / "Cargo.toml"
        config = cargo.read_text()
        if config.count('allow-dirty = ["ci"]') != 1:
            raise ValueError("missing checked generation exception")
        cargo.write_text(config.replace('allow-dirty = ["ci"]', "allow-dirty = []"))
        subprocess.run(
            ["dist", "generate", "--mode", "ci"],
            cwd=copy,
            check=True,
            timeout=120,
            capture_output=True,
        )
        result = transform((copy / WORKFLOW).read_text())
        if check:
            if (root / WORKFLOW).read_text() != result:
                raise ValueError(
                    "release workflow is stale; run python scripts/generate_release_workflow.py"
                )
        else:
            (root / WORKFLOW).write_text(result)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    generate(Path(__file__).resolve().parent.parent, parser.parse_args().check)
