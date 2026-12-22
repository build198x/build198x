# Release artifacts require producer source-lock evidence

**Status:** Active for the Build198x first rollout of umbrella #137, agreed on
2026-10-16. Follows the producer check implemented in Asm198x #684.

Both package tags and the two-package PR plan retain unsigned per-package,
per-target receipts. The packaging command must succeed and Cargo.lock must match
the checkout commit before and after it runs. Receipts bind committed/before/after
lock hashes, source commit, version, target, producer run/attempt/job and actual
archive/extracted-executable hashes. Empty plans, omitted packages, stale receipts
and missing/changed identities fail. This is source-lock evidence, not a compiled
per-binary dependency/features graph or a cryptographic signer claim.

**Amended 2026-11-30 (#116):** macOS executables are re-signed inside the
packaging wrapper, after `dist build` and before receipts are written, so a
receipt binds the *signed* archive and executable that ship. Receipts are
schema 2 and record `executable_signature`: `adhoc` or `developer-id` on macOS,
`none` elsewhere. The receipt itself stays unsigned. The signature is a
separate claim, checked on the macOS hosts: `codesign --verify --strict` must
pass, and Gatekeeper must accept a Developer ID signature as `Notarized
Developer ID`, with the hardened runtime, and reject an ad-hoc one. Gatekeeper
judges the signature itself (`spctl --assess --type open --context
context:primary-signature`), because `--type execute` rejects every bare
executable as "not an app". Release runs sign with the Developer ID and
notarise; every other run signs ad hoc. The signing credentials reach only the
macOS release build step, and the packaging command it wraps never sees them.
Re-signing updates the archive's `.sha256` and the manifest's
checksum, because dist builds the Homebrew formula and `sha256.sum` from the
manifest; release verification requires both to name the signed archives.

**Amended 2026-12-22:** an archive built by an earlier attempt of the same run
now qualifies, so a retry re-runs only the jobs that failed. Requiring the same
attempt meant every retry rebuilt all five archives and needed two Apple
Silicon runners within one attempt. GitHub was short of them, and
`build198x-adf` 0.8.3 failed eleven attempts, six of them after its Apple
Silicon build had succeeded. Every attempt of a run builds the same commit.
The receipt must still match that commit, its lockfile, and the archive and
executable hashes, and one from another run or a later attempt still fails.
Asm198x has worked this way since 2026-12-16.

Before hosting, the existing reusable package job independently verifies every
selected receipt on all five native hosts. Existing Homebrew install, checksum
rejection and native-output smoke tests remain required on both Linux hosts.
Qualification cannot be skipped, missing, cancelled or failed and still publish.
Receipts travel with producer artifacts and the existing release asset upload.
No release is implicitly authorised by this decision.

This narrowly overrides the direct `dist generate` CI maintenance instruction in
the 198x family's decision *198x standard project skeleton* (private) and the former Cargo.toml comment.
Use `python scripts/generate_release_workflow.py` (or `--check`). cargo-dist 0.32.0–0.34.0
allows skipped custom jobs to reach hosting; the checked wrapper preserves its
full output, makes the package job wait for global artifacts, requires its success
at hosting, wraps local packaging and uploads receipts. It rejects changed template
anchors. `allow-dirty = ["ci"]` delegates complete comparison to this wrapper;
only its disposable generation copy removes the exception. Every candidate job
checks full regeneration. Revisit when upstream supplies the same strict gate.

Historical releases acquire no receipt or new qualification claim from this
change. Actual post-publication reconciliation needs a future authorised release;
this rollout does not manufacture build-time evidence for old binaries.
