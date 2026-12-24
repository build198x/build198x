; Amstrad CPC: prints through the firmware.

        ld a,1
        call $bc0e              ; SCR SET MODE 1
        ld bc,0
        xor a
        call $bc32              ; pen 0, the background: black
        ld bc,$1a1a
        ld a,1
        call $bc32              ; pen 1, the text: bright white
        ld bc,0
        call $bc38              ; black border while it checks
        jp check

putc:   push ix
        push de
        push af
        call $bb5a              ; TXT OUTPUT
        pop af
        cp 13                   ; it needs a line feed as well
        ld a,10
        call z,$bb5a
        pop de
        pop ix
        ret

page:   ret                     ; nothing here uses the extra memory

good:   ld bc,$1212             ; bright green
        jr edge
bad:    ld bc,$0606             ; bright red
edge:   jp $bc38                ; SCR SET BORDER

