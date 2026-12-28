; Master System: sets up the video chip itself, because the console has no
; routines to call. build.py adds the tiles, map and colours made by
; `build198x tiles`, and `glyphs`, the tile for each character from space to Z.

VDATA   equ $be
VCTRL   equ $bf
cursor  equ $c000               ; where the next character goes in the map
failed  equ $c002
first   equ $c003

        di
        ld sp,$dff0
        jp setup
        defs $66-$,0
        retn                    ; the Pause button

setup:  ld hl,0                 ; the usual banks, in case they aren't there yet
        ld ($fffc),hl
        ld hl,$0201
        ld ($fffe),hl
        ld hl,quiet
        ld bc,$047f
        otir
        ld hl,regs
        ld bc,22*256+VCTRL
        otir
        ld hl,$c000
        call where
        ld hl,colours
        ld bc,32*256+VDATA
        otir
        ld hl,$4000
        call where
        ld hl,tiles
        ld de,TILE_BYTES
        call copy
        ld hl,$7800
        call where
        ld hl,map
        ld de,1536
        call copy
        ld hl,$7f00
        call where
        ld hl,ball
        ld de,3
        call copy
        ld hl,$7f80
        call where
        ld hl,ball+3
        ld de,4
        call copy
        ld hl,$7842             ; row 1, column 1
        ld (cursor),hl
        xor a
        ld (failed),a
        ld a,$c2                ; display on, with 8x16 sprites
        ld c,$81
        call setreg
        jp check

where:  ld a,l
        out (VCTRL),a
        ld a,h
        out (VCTRL),a
        ret

copy:   ld a,(hl)
        out (VDATA),a
        inc hl
        dec de
        ld a,d
        or e
        jr nz,copy
        ret

setreg: out (VCTRL),a
        ld a,c
        out (VCTRL),a
        ret

; Prints A. The chip needs a gap between bytes while it is showing a picture.
putc:   push hl
        push de
        ld hl,(cursor)
        cp 13
        jr z,down
        push hl
        ld e,a
        ld d,0
        call where
        ld hl,glyphs-32
        add hl,de
        ld a,(hl)
        out (VDATA),a
        pop hl
        inc hl
        inc hl
        xor a
        out (VDATA),a
        jr moved
down:   ld a,l                  ; the start of the next row, one column in
        and $c0
        add a,$42
        ld l,a
        jr nc,moved
        inc h
moved:  ld (cursor),hl
        pop de
        pop hl
        ret

page:   ld ($ffff),a            ; the bank at $8000
        ret

good:   ld a,2                  ; green
        jr edge
bad:    ld a,3                  ; red
edge:   ld c,$87
        jr setreg

quiet:  db $9f,$bf,$df,$ff
regs:   db $06,$80,$82,$81,$ff,$82,$ff,$83,$ff,$84,$ff,$85
        db $fb+SPRITE_TILE_BANK*4,$86,$00,$87,$00,$88,$00,$89,$ff,$8a
ball:   db 127,127,208
        db 112,SPRITE_BALL_0,120,SPRITE_BALL_1

