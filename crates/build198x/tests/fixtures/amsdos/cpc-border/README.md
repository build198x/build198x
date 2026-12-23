# Amstrad CPC disc

`border.bin` is 18 bytes of Z80. It turns interrupts off, switches the ROMs
out, sets the border bright red and loops. `tests/amsdos_cli.rs` makes this disc
from it:

```sh
build198x amsdos --code border.bin --load-address 16384 -o border.dsk
```

`border.dsk` here is cut short after the first track, which holds everything, to
keep the repository small. The command writes all 194,816 bytes, and the other
sectors are filled with `&E5`. On a CPC664 or CPC6128, type `RUN"DISC` and press
RETURN; the border turns red.
