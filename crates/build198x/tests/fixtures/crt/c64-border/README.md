# A C64 cartridge that starts a program

`border.bin` is six bytes of 6502 for `$8020`, written for this example: it
changes the border's colour for ever.

```
$8020  INC $D020
$8023  JMP $8020
```

`border.crt` is what `build198x crt` makes of it:

```sh
build198x crt --code border.bin --load-address 32800 --name BORDER -o border.crt
```

It is an 8K cartridge. The first 30 bytes of its ROM are the generated header
and start-up.
