# Decision: the Play198x boundary — preview is a diagnostic, decode is scoped

**Status:** Active. Interprets the 198x family's decisions
*Build198x is a sibling: the build-tools pipeline (asset conversion, packing, media mastering)* (private) and
*Play198x is a sibling: the retro media player/viewer (audio, image, animation)* (private) for this
workspace.

**Date:** 2026-06-11. Amended 2026-12-23: exporting existing media is this
workspace's job, because Play198x is read-only.

## The decision

1. **Preview output is a converter diagnostic, not a viewer.** The CLI may render
   a PNG preview *of its own conversion result* so a human (or agent) can inspect
   what was just produced. Showing or playing existing files is Play198x's verb
   and stays out of this workspace — the drift trigger in the Build198x charter
   ("not a media player") is read exactly this way.

2. **Codecs carry decode as well as encode — deliberately.** Round-trip tests need
   decode anyway, and the decode halves are the natural shared layer Play198x
   later consumes (origin brainstorm R6: shared layers throughout). This is
   recorded sharing, not scope drift.

3. **Decode scope is bounded:** what our encoder emits, plus files saved by the
   period programs. The decoders live in Format198x, which tests them on
   private collections of those files and publishes the results. Robust
   arbitrary-wild-file decoding (truncated variants, packer quirks beyond the
   spec'd format) is Play198x's problem space, not this workspace's.

4. **Writing existing media out in another format is conversion, and belongs
   here.** Play198x is a player and inspector: it reads media and writes none.
   Turning an existing SCREEN$ into a PNG, or a module into a WAV, is therefore
   Build198x's job, even though the output is a modern format. This settles who
   owns the job; it builds nothing. An export tool still waits for a concrete
   need, like every other tool here, and clause 3 still bounds our own decoders.

## Drift triggers

- **"Add a `view` subcommand"** — no; that's Play198x. Preview renders *the file
  just produced*, in the same invocation or from the report's output path.
- **"Add an export command to Play198x"** — no; that's conversion, for here.
- **"Harden the decoder for every wild file in TOSEC"** — out of scope; see
  clause 3. File gaps as Play198x roster notes instead.
