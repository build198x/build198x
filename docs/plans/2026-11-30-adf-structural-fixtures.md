# Finish the ADF corruption fixtures (#11)

#97 shipped `boot-checksum` and `root-checksum`. This plan adds the rest of
#11: bitmap, directory chain, OFS data block and extension block faults.

## Interface (agreed 2026-11-30)

One name per fault, each with one fixed checksum behaviour:

- A `*-checksum` name flips the low bit of that block's stored checksum and
  nothing else (`checksum_repaired: false`).
- Every other name changes one structural field and then recomputes the
  checksum of each block it touched, so only the structural check trips
  (`checksum_repaired: true`).
- Faults that live in a file or directory take `--path <amiga-path>`. Volume-wide
  faults take none, and their receipt reports `"path": null` as today.

The receipt keeps the #97 schema. `block`, `byte_offset`, `old_value` and
`new_value` describe the named field, not the repaired checksum.

## Oracle

Before writing anything, the tool reopens the mutated image and requires both:

1. `Disk::verify()` fails with the expected `what` (for structural faults this
   is often `"filesystem structure"`, because `verify` defers to `check`).
2. `Disk::check()` reports exactly the expected set of `Problem`s, matched by
   variant and its `what`/`field`. An extra or missing problem means the fault
   landed at the wrong layer, so the tool refuses.

The expected sets below are predictions from reading
`format198x-commodore-amiga-adf` 0.3.5. Each step's tests measure them; where
a measurement differs, the test records the measured set and the PR says why.

## Mutations

| Group | Name | Change | `verify` | `check` |
|---|---|---|---|---|
| Bitmap | `bitmap-checksum` | flip bitmap checksum | bitmap checksum | Checksum(bitmap) |
| Bitmap | `bitmap-free --path P` | mark P's header block free | filesystem structure | AllocatedButFree |
| Directory | `header-checksum --path P` | flip P's header checksum | header checksum | Checksum(header) |
| Directory | `hash-chain-loop --path P` | P's hash-chain link points at P | directory cycle | Cycle(directory) — measured; `check` keeps one visited set, so any revisit is a directory cycle |
| Directory | `hash-chain-range --path P` | P's hash-chain link points past the disk | block pointer out of range | BlockOutOfRange(hash chain) |
| OFS data | `data-checksum --path P` | flip first data block's checksum | OFS data-block checksum | Checksum(data) twice — measured; `check` reads each data checksum from the pointer table and again along the chain |
| OFS data | `data-owner --path P` | first data block names the wrong header | filesystem structure | InvalidField(header key) |
| OFS data | `data-sequence --path P` | first data block's sequence number off by one | filesystem structure | InvalidField(sequence) |
| OFS data | `data-next --path P` | first data block's next pointer cut to 0 | filesystem structure | DataChainMismatch, ShortFile |
| Extension | `extension-checksum --path P` | flip last extension block's checksum | extension-block checksum | Checksum(extension) |
| Extension | `extension-loop --path P` | last extension block links to itself | extension chain loop | Cycle(extension) |
| Extension | `extension-range --path P` | last extension block links past the disk | block pointer out of range | BlockOutOfRange(extension) |

`root-type` from #11's list is left out: `root-checksum` already covers the
root block, and nothing downstream has asked for a type fault.

The extension mutations damage a file's last extension block, so no later
extension block is cut off.

The hash-chain mutations accept only the last entry in a chain. Replacing a
non-zero link would also cut off the entries after it, which is a second fault.

Selectors fail with exit 1 and a plain reason when the path is missing, is the
wrong kind (a directory for `data-*`), is on the wrong filesystem (FFS for
`data-*`), or has no block to damage (no data blocks, fewer than two for
`data-next`, no extension block). Usage errors keep exit 2.

## Steps

One PR per group, each closing its rows of #11 and passing workspace Clippy,
format and tests before review.

1. **Bitmap** (`crates/build198x-adf/src/fixture.rs`, `tests/mutate_cli.rs`,
   README, this plan). Generalise the fixture runner: a mutation table, the
   two-part oracle, `--path` parsing and `checksum_repaired`. Add the two bitmap
   rows. Verify: both rows on DD/OFS and HD/FFS, plus a test that flips the
   oracle (expected set wrong) and sees the tool refuse.
2. **Directory**: the three directory rows, tested on a file and on a
   subdirectory, and on a path that shares a hash bucket with another entry.
3. **OFS data**: the four data rows on OFS, refusal on FFS and on an empty file.
4. **Extension**: the three extension rows on a file large enough to need an
   extension block (more than 72 data blocks), and refusal on a small file.
5. Update #11's checklist and close it once the last group merges. Release
   through the normal release PR, then check the published binary makes one
   fixture per group that `verify` rejects at the named layer.
