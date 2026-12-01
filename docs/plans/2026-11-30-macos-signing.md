# Sign and notarise the macOS binaries (#116)

**Status: done.** Shipped in 0.3.3 (#121, #122, #125, #127, #128, #130), and
#116 is closed. Step 3 changed: double-clicking a downloaded command-line
binary in Finder is refused whatever its signature (1Password's notarised
`op` too), and the maintainer's Terminal skips Gatekeeper, so #116 closed on
Gatekeeper's own verdict (`Notarized Developer ID`) instead. The README says
to run a downloaded binary from Terminal.

The macOS release binaries are only ad-hoc signed, so Gatekeeper refuses to
open a copy downloaded in a browser. Steve's paid Apple Developer Program
membership, as Account Holder, can issue the Developer ID certificate that
fixes this. cargo-dist 0.34.0 has no macOS signing (upstream
axodotdev/cargo-dist#1121), so this is a custom step in our release workflow.

## What changes for users

- A macOS binary downloaded in a browser opens without a Gatekeeper prompt.
  The first run checks Apple's notarisation service online: Apple can staple
  a ticket to an app, `.dmg` or `.pkg`, but not to a bare command-line
  binary inside a `.tar.xz`.
- Homebrew and installer users notice nothing; they weren't blocked.
- Windows is unchanged. SmartScreen needs a separate Windows certificate.

## Where signing happens

`scripts/source_lock.py build` wraps `dist build`, then records each
archive's and executable's SHA-256 in a receipt that all five hosts verify
before anything publishes (`decisions/producer-source-locks.md`). Signing goes
**inside that wrapper**, on the two macOS targets only, after `dist build`
and before the receipts are written:

1. Unpack the archive `dist` made, sign the executable, and repack it with the
   same member layout.
2. Rewrite the archive's `.sha256` file.
3. Let the existing code record the receipts, which now name the signed bytes
   that ship.

How it signs depends on the run:

- **Release runs** (tag push or manual recovery): use the Developer ID
  Application identity with the hardened runtime and a secure timestamp
  (`codesign --options runtime --timestamp`), then submit to Apple with
  `xcrun notarytool submit --wait` and fail the job unless Apple accepts.
- **Every other run** signs ad hoc (`codesign -s -`). Pull requests package
  only the Linux targets, so the macOS path runs in a manual *Candidate
  packages* run, which covers all five hosts: unpack, sign, repack, re-hash,
  receipt, and the `codesign` and Gatekeeper checks.

The certificate goes into a temporary keychain made for the job and deleted
afterwards. No secret reaches a log, a receipt or an artifact. Only the macOS
release build step receives the secrets, and `source_lock.py` strips them from
the environment of `dist build`, so no dependency's build script can read them.
A failing Apple tool reports its own output, never its command line.

A manual *Candidate packages* run can ask for `macos_signing: developer-id`.
It signs and notarises exactly as a release does, without publishing, so the
whole chain can be proved before a release depends on it.

## Checks

- **The five-host verification job** gains, on both macOS hosts:
  `codesign --verify --strict` on the extracted executable. On release runs it
  also requires Gatekeeper to report `source=Notarized Developer ID` and the
  signature to carry the hardened runtime; that only passes once notarisation
  has succeeded. The control: an ad-hoc-signed binary must be rejected.
  `spctl --assess --type execute` rejects *every* bare executable as "not an
  app", even a notarised one such as 1Password's `op`, so step 1's control
  could never fail. The check uses `spctl --assess --type open --context
  context:primary-signature`, which accepts `op` as `Notarized Developer ID`,
  accepts Apple's own `/bin/ls` as `Apple System` (refused by both modes), and
  rejects an ad-hoc binary.
- **The Homebrew formula** must carry the signed archives' SHA-256. Tested
  locally with dist 0.34.0: dist builds the formula and `sha256.sum` from the
  **manifest's** checksums, not from the archives or their `.sha256` files, so
  signing updates all three. Release verification (`--check-formulae`)
  requires the formulae and `sha256.sum` to name each archive's real SHA-256.
  A candidate run builds its formula before signing, so it skips this check.
- **The audit** (`audit-workflows.yml`) runs unchanged, and a release from this
  change must still produce byte-identical outputs on every host.

## Decision record

`producer-source-locks.md` says receipts are "not … a cryptographic signer
claim". Amend it in the same change: receipts bind the *signed* macOS archives
and executables, and the Developer ID signature is a separate claim, checked
by `codesign` and `spctl` on the macOS hosts. Releases before this one stay
unsigned, and no claim is made for them.

## What Steve sets up (one-off, only the Account Holder can)

1. **Developer ID Application certificate.** In Certificates, Identifiers &
   Profiles, add a *Developer ID Application* certificate (G2 Sub-CA), using
   a certificate signing request from Keychain Access. Install it, then export
   it with its private key as a `.p12` with a strong password.
2. **App Store Connect API key** for notarisation. In App Store Connect →
   Users and Access → Integrations → Team Keys, create a key with *Developer*
   access. Download the `.p8` (it can be downloaded only once), and note its
   Key ID and the Issuer ID.
3. **GitHub secrets** on `build198x/build198x`:
   `MACOS_CERTIFICATE_P12` (the `.p12`, base64), `MACOS_CERTIFICATE_PASSWORD`,
   `APPLE_API_KEY_P8` (the `.p8`, base64), `APPLE_API_KEY_ID`,
   `APPLE_API_ISSUER_ID`. The signing identity name and Team ID are read from
   the certificate, so they need no secret.

## Steps

1. Amend the decision record and add the ad-hoc signing path to
   `source_lock.py` and the generated workflow. Verify on a PR run: the macOS
   archives are re-signed and re-hashed, receipts verify on all five hosts, the
   formula carries the new checksums, and the `spctl` control fails as expected.
2. Add the Developer ID and notarisation path behind the secrets. Verify with
   a manual candidate run (`macos_signing: developer-id`): each macOS build log
   must show "Notarisation of … Accepted" for both executables, and the
   verification job on both macOS hosts must report them `Notarized Developer
   ID`. The next release repeats this before anything publishes, so a failed
   signature or notarisation stops the release.
3. Download that release's macOS archive in a browser and confirm it opens
   without a Gatekeeper prompt, then close #116.

Step 1 needs no secrets; step 2 waits for Steve's setup.
