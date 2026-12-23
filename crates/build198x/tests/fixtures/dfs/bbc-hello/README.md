# BBC Micro disc

`hello.bin` is a small machine-code program that prints `LOADED FROM DISC` and
returns to BASIC. `tests/dfs_cli.rs` makes this disc from it:

```sh
build198x dfs --code hello.bin --load-address 6400 --name HELLO -o hello.ssd
```

`hello.ssd` here is cut short after the last file, to keep the repository small.
The command writes all 204,800 bytes, and the rest are zeros. Both forms work in
Emu198x and MAME: hold SHIFT and press BREAK.
