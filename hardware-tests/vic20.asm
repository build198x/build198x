; VIC-20: prints through the KERNAL.

PTR     = $fb
BADLO   = $fd
BADHI   = $fe
FIRST   = $02a7                 ; free RAM below the screen
SAVEX   = $02a9

        lda #$08                ; black screen, black border
        sta $900f
        lda #$93                ; clear the screen
        jsr $ffd2
        lda #$05                ; white text
        jsr $ffd2
        jmp check

putc    jmp $ffd2               ; CHROUT

good    lda #$0d                ; green
        bne edge
bad     lda #$0a                ; red
edge    sta $900f
        rts

