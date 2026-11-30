#!/usr/bin/env python3
"""Combine the hosts' audit reports: same bytes everywhere, and every outcome.

Writes a Markdown summary (to $GITHUB_STEP_SUMMARY when set) and baseline.json.
Exits 1 when any host failed a check or the hosts disagree on any output, so a
red run means there are findings to read.

usage: compare.py --reports DIR --out DIR
"""

import argparse
import json
import os
import sys
from pathlib import Path

ORDER = ["independent", "control", "sibling", "unchanged", "behaviour"]


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--reports", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    a = parser.parse_args()
    reports = [
        json.loads(p.read_text()) for p in sorted(a.reports.glob("**/report.json"))
    ]
    if not reports:
        print("no reports found", file=sys.stderr)
        return 1
    hosts = [r["target"] for r in reports]

    names = sorted({name for r in reports for name in r["artifacts"]})
    differing = {}
    for name in names:
        seen = {r["target"]: r["artifacts"].get(name) for r in reports}
        if len(set(seen.values())) != 1:
            differing[name] = seen

    checks: dict[str, dict] = {}
    for r in reports:
        for result in r["results"]:
            row = checks.setdefault(
                result["check"], {"evidence": result["evidence"], "hosts": {}}
            )
            row["hosts"][r["target"]] = {
                "outcome": result["outcome"],
                "detail": result["detail"],
            }
    failed = sorted(
        c
        for c, row in checks.items()
        if any(h["outcome"] == "failed" for h in row["hosts"].values())
    )
    missing = sorted(c for c, row in checks.items() if len(row["hosts"]) != len(hosts))

    mark = {"passed": "✅", "failed": "❌", "skipped": "⏭️", None: "—"}
    lines = [
        "# Workflow audit",
        "",
        (
            "Only **independent** results speak to correctness. **unchanged** means the output matches an earlier "
            "Build198x output; **sibling** means another 198x tool agrees. See `scripts/audit/run_workflows.py`."
        ),
        "",
        "| Host | build198x | build198x-adf |",
        "|---|---|---|",
        *[
            f"| {r['target']} | {r['versions'].get('build198x', '?')} | {r['versions'].get('build198x-adf', '?')} |"
            for r in reports
        ],
        "",
        f"**Same bytes on every host:** {len(names) - len(differing)} of {len(names)} outputs"
        + (
            ""
            if not differing
            else f"; **{len(differing)} differ**: " + ", ".join(sorted(differing)[:20])
        ),
        "",
        "| Evidence | Check | " + " | ".join(hosts) + " |",
        "|---|---|" + "---|" * len(hosts),
    ]
    for check, row in sorted(
        checks.items(), key=lambda item: (ORDER.index(item[1]["evidence"]), item[0])
    ):
        cells = [mark[row["hosts"].get(h, {}).get("outcome")] for h in hosts]
        lines.append(f"| {row['evidence']} | {check} | " + " | ".join(cells) + " |")
    if failed:
        lines += ["", "## Failed checks", ""]
        for check in failed:
            for host, result in checks[check]["hosts"].items():
                if result["outcome"] == "failed":
                    lines.append(f"- **{check}** on {host}: {result['detail'][:300]}")
    summary = "\n".join(lines) + "\n"

    a.out.mkdir(parents=True, exist_ok=True)
    (a.out / "summary.md").write_text(summary)
    (a.out / "baseline.json").write_text(
        json.dumps(
            {
                "hosts": [
                    {"target": r["target"], "versions": r["versions"]} for r in reports
                ],
                "outputs": len(names),
                "differing": differing,
                "checks": checks,
                "missing": missing,
            },
            indent=2,
        )
        + "\n"
    )
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as handle:
            handle.write(summary)
    print(summary)
    return 1 if failed or differing or missing else 0


if __name__ == "__main__":
    sys.exit(main())
