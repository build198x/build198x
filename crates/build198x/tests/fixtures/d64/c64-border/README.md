# A C64 disk that starts a machine-code program

`border.bin` is six bytes of 6502 for `$C000`, written for this example: it
changes the border's colour for ever.

```
$C000  INC $D020
$C003  JMP $C000
```

`border.d64` is what `build198x d64` makes of it:

```sh
build198x d64 --code border.bin --load-address 49152 --name BORDER -o border.d64
```

The first file is the generated loader, and the second, `CODE`, is the program.
`LOAD"*",8` and `RUN` start it.
