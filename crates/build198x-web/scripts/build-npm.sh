#!/usr/bin/env bash
# Builds @build198x/web into crates/build198x-web/pkg, and publishes it with
# --publish. The package's name comes from [package.metadata.npm] in
# Cargo.toml; its version is the crate's, which is the workspace release
# version, so each build198x release publishes the lint it released. Publishing runs only from .github/workflows/publish-npm.yml,
# on a release tag, with npm trusted publishing and provenance (the 198x family's decision *Browser bundles ship as npm
# packages, built once by their producer* (private)); the first version of a
# new package is published by hand, once.
set -euo pipefail

crate_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
publish=0
if [ "${1:-}" = "--publish" ]; then
  publish=1
fi

read_meta() {
  python3 - "$crate_dir/Cargo.toml" "$1" <<'META'
import re, sys
text = open(sys.argv[1]).read()
parts = text.split("[package.metadata.npm]", 1)
if len(parts) < 2:
    sys.exit("Cargo.toml has no [package.metadata.npm] section")
body = re.split(r"\n\[", parts[1], maxsplit=1)[0]
found = re.search(r'^' + sys.argv[2] + r'\s*=\s*"([^"]+)"', body, re.M)
if not found:
    sys.exit("[package.metadata.npm] has no " + sys.argv[2])
print(found.group(1))
META
}
package_name="$(read_meta name)"
package_version="$(cargo metadata --no-deps --format-version 1 --manifest-path "$crate_dir/Cargo.toml" |
  python3 -c 'import json, sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] == "build198x-web"))')"

cd "$crate_dir"
wasm-pack build --target web --release --out-dir pkg --out-name build198x_web

python3 - "$package_name" "$package_version" <<'PY'
import json, sys
name, version = sys.argv[1], sys.argv[2]
path = "pkg/package.json"
with open(path) as f:
    pkg = json.load(f)
pkg["name"] = name
pkg["version"] = version
files = pkg.get("files", [])
if "README.md" not in files:
    files.append("README.md")
pkg["files"] = files
with open(path, "w") as f:
    json.dump(pkg, f, indent=2)
    f.write("\n")
print(f"{name}@{version}")
PY

wasm="pkg/build198x_web_bg.wasm"
echo "built $(wc -c < "$wasm" | tr -d ' ') bytes raw / $(gzip -9 -c "$wasm" | wc -c | tr -d ' ') bytes gzipped"

if [ "$publish" -eq 1 ]; then
  if [ ! -f pkg/package.json ] || [ ! -f pkg/README.md ]; then
    echo "error: pkg/ is missing package.json or README.md; not publishing" >&2
    exit 1
  fi
  cd pkg
  if npm view "$package_name@$package_version" version >/dev/null 2>&1; then
    echo "already published: $package_name@$package_version"
    exit 0
  fi
  npm publish --access public --provenance
  echo "waiting for $package_name@$package_version to be served..."
  for _ in $(seq 1 60); do
    if npm view "$package_name@$package_version" version >/dev/null 2>&1; then
      echo "live: $package_name@$package_version"
      exit 0
    fi
    sleep 10
  done
  echo "error: publish reported success but the registry isn't serving it yet" >&2
  exit 1
fi
