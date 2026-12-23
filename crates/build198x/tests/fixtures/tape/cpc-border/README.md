# Amstrad CPC tape

`border.cdt` is the smallest useful CPC tape:

```sh
build198x tape --machine amstrad-cpc --code border.bin --load-address 16384 -o border.cdt
```

`border.bin` is 18 bytes of Z80. It turns interrupts off, switches the ROMs
out, sets the border bright red and loops. On a CPC464, type `RUN"`, press
RETURN, then any key; the border turns red when it has loaded.

`tests/tape_cli.rs` rebuilds the tape and compares it byte for byte, so this
file changes only when the tape master's output changes on purpose.
