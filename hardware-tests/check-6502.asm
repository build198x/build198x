; Checks that a program's data arrived intact, then says so on the screen.
; build.py puts a machine's own file in front of this one. That file supplies
; `putc`, `good` and `bad`, and build.py adds the area to check, `FROM` to `TO`,
; and the title at `words`.
;
; The area is filled with a pattern worked out from its address, so a byte that
; is wrong, missing or in the wrong place shows up.

check   ldx #0
        jsr puts
        lda #<FROM
        sta PTR
        lda #>FROM
        sta PTR+1
        lda #0
        sta BADLO
        sta BADHI
        tay
byte    lda PTR                 ; the pattern: (low xor high) + high
        eor PTR+1
        clc
        adc PTR+1
        cmp (PTR),y
        beq same
        lda BADLO
        ora BADHI
        bne count
        lda PTR
        sta FIRST
        lda PTR+1
        sta FIRST+1
count   inc BADLO
        bne same
        inc BADHI
same    inc PTR
        bne more
        inc PTR+1
more    lda PTR
        cmp #<TO
        bne byte
        lda PTR+1
        cmp #>TO
        bne byte
        lda BADLO
        ora BADHI
        bne wrong
        ldx #passed-words
        jsr puts
        jsr good
stop    jmp stop
wrong   ldx #badis-words
        jsr puts
        lda BADHI
        jsr hex
        lda BADLO
        jsr hex
        ldx #atis-words
        jsr puts
        lda FIRST+1
        jsr hex
        lda FIRST
        jsr hex
        ldx #failis-words
        jsr puts
        jsr bad
        jmp stop

puts    lda words,x
        beq putsend
        stx SAVEX
        jsr putc
        ldx SAVEX
        inx
        bne puts
putsend rts

hex     pha
        lsr
        lsr
        lsr
        lsr
        jsr digit
        pla
        and #15
digit   ora #$30
        cmp #$3a
        bcc digit1
        adc #6
digit1  jmp putc

passed  !text 13, 13, "PASS", 13, 13, 0
badis   !text 13, 13, "BAD ", 0
atis    !text " FROM ", 0
failis  !text 13, "FAIL", 13, 13, 0
