# MSX disk

`border.bin` is 11 bytes of Z80. It turns interrupts off, sets the border dark
red and loops. `tests/msxdos_cli.rs` makes this disk from it:

```sh
build198x msxdos --code border.bin --load-address 36864 -o border.dsk
```

`border.dsk` here is cut short after its last file, to keep the repository small.
The command writes all 368,640 bytes, and the rest are zero. Put it in an MSX
with a disk drive and turn it on; the border turns red.
