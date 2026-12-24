; BBC Micro: prints through the MOS, in MODE 7.

PTR     = $70                   ; zero page the BASIC manual leaves free
BADLO   = $72
BADHI   = $73
FIRST   = $74
SAVEX   = $76

        lda #22
        jsr $ffee
        lda #7
        jsr $ffee
        jmp check

putc    jmp $ffe3               ; OSASCI, which starts a new line on 13

good    ldx #146                ; green graphics
        bne edge
bad     ldx #145                ; red graphics
edge    stx PTR
        ldy #6                  ; six solid rows
row     lda PTR
        jsr $ffee               ; OSWRCH
        ldx #39
        lda #255
block   jsr $ffee
        dex
        bne block
        dey
        bne row
        rts

