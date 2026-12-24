; Commodore 64: prints through the KERNAL.

PTR     = $fb
BADLO   = $fd
BADHI   = $fe
FIRST   = $02a7                 ; free RAM below the screen
SAVEX   = $02a9

        lda #RAMMAP             ; what the CPU sees at $a000
        sta $01
        lda #0
        sta $d020
        sta $d021
        lda #$93                ; clear the screen
        jsr $ffd2
        lda #$05                ; white text
        jsr $ffd2
        jmp check

putc    jmp $ffd2               ; CHROUT

good    lda #5                  ; green
        bne edge
bad     lda #2                  ; red
edge    sta $d020
        rts

