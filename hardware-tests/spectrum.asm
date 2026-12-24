; ZX Spectrum: prints through the 48K ROM.

        di                      ; bank 7 holds a byte the +2A and +3 ROM changes
        ld a,56                 ; black on white, whatever the loader used
        ld (23693),a
        ld (23624),a            ; the bottom two lines as well
        call $0d6b              ; CLS
        ld a,2
        call $1601              ; print to the main screen
        jp check

putc:   push ix
        push de
        rst 16
        pop de
        pop ix
        ret

page:   push bc                 ; puts bank A at $c000; no effect on a 48K
        ld bc,$7ffd
        or $10
        out (c),a
        pop bc
        ret

good:   ld a,4
        jr edge
bad:    ld a,2
edge:   out (254),a
        ret

