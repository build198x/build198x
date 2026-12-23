# BBC Micro tape

`hello.uef` is a small machine-code tape:

```sh
build198x tape --machine acorn-bbc-micro --code hello.bin --load-address 6400 --name HELLO -o hello.uef
```

`hello.bin` is 45 bytes of 6502. It prints `LOADED FROM TAPE` and goes back to
BASIC with `*BASIC`. On a Model B, type `*RUN HELLO`, or `*RUN ""` for the next
file on the tape.

`rom-block.bin` is the same program as MOS 1.20 saved it in Emu198x,
from the `*` to the last checksum:

```text
*SAVE HELLO FFFF1900 FFFF192D FFFF1900
```

`tests/tape_cli.rs` rebuilds the tape, compares it byte for byte, and checks
that it holds the ROM's block exactly.
