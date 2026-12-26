; MSX: prints through the BIOS, in SCREEN 1.

        call $00cc              ; ERAFNK: no function key names
        ld hl,$010f             ; white text on black
        ld ($f3e9),hl
        ld a,1                  ; black border while it checks
        ld ($f3eb),a
        call $006f              ; INIT32: SCREEN 1
        ld hl,0
        ld (failed),hl          ; clears `first` too
        ld (failed+1),hl
        jp check

; A cartridge can't write to itself, so these go in BASIC's line buffer, which
; nothing uses while this runs.
failed  equ $f55e
first   equ $f55f

putc:   push ix
        push de
        push af
        call $00a2              ; CHPUT
        pop af
        cp 13                   ; it needs a line feed as well
        ld a,10
        call z,$00a2
        pop de
        pop ix
        ret

page:   ret                     ; nothing here uses the extra memory

good:   ld b,2                  ; green
        jr edge
bad:    ld b,8                  ; red
edge:   ld c,7
        jp $0047                ; WRTVDP: the border's colour

