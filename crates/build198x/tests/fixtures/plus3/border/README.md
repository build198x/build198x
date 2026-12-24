# A +3 disk that starts a program

`border.bin` is seven bytes of Z80 for 32768, written for this example: it
steps the border through the eight colours for ever.

```
32768  INC A
       AND 7
       OUT (254),A
       JR 32768
```

`border.dsk` is what `build198x plus3` makes of it, with its generated loader:

```sh
build198x plus3 --code border.bin --load-address 32768 -o border.dsk
```
