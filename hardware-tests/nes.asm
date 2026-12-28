; NES: checks that the cartridge's program and tile ROMs are intact, then says
; so on the screen. build.py adds the tiles, map and colours made by
; `build198x tiles`, and `glyphs`, the tile for each character from space to Z.
;
; The picture stays off until the end, so the video memory is free to use.

PPUCTRL   = $2000
PPUMASK   = $2001
PPUSTATUS = $2002
PPUSCROLL = $2005
PPUADDR   = $2006
PPUDATA   = $2007
sprites   = $0200

.segment "ZEROPAGE"
ptr:    .res 2                  ; the byte being checked
wrong:  .res 2                  ; how many are wrong in this area
first:  .res 2                  ; and where the first is
area:   .res 1                  ; where this area is in the table
row:    .res 2                  ; the start of the line being printed
cursor: .res 2                  ; where the next character goes
text:   .res 2
failed: .res 1

.segment "HEADER"
        .byte "NES",$1a,2,1,1,0 ; 32 KB of program, 8 KB of tiles, no mapper
        .res 8,0

.segment "CODE"
reset:  sei
        cld
        ldx #$40
        stx $4017               ; no sound interrupts
        ldx #$ff
        txs
        inx
        stx PPUCTRL
        stx PPUMASK
        stx $4010
        stx $4015
        stx failed
        bit PPUSTATUS
warm1:  bit PPUSTATUS           ; the video chip needs two frames to wake up
        bpl warm1
warm2:  bit PPUSTATUS
        bpl warm2

        lda #$20                ; the map and its palettes
        ldx #0
        jsr where
        lda #<map
        sta ptr
        lda #>map
        sta ptr+1
        ldx #4
        ldy #0
fill:   lda (ptr),y
        sta PPUDATA
        iny
        bne fill
        inc ptr+1
        dex
        bne fill
        lda #$f8                ; the sprites: off the bottom, then the ball
hide:   sta sprites,x
        inx
        bne hide
put:    lda ball,x
        sta sprites,x
        inx
        cpx #16
        bne put

        lda #$20                ; row 2, column 2
        sta row+1
        lda #$42
        sta row
        sta cursor
        lda #$20
        sta cursor+1
        lda #<title
        ldy #>title
        jsr puts

        ldx #0
next:   stx area
        lda areas,x             ; what it is called
        ldy areas+1,x
        bne check
        jmp done
check:  jsr puts
        ldx area
        lda areas+2,x
        sta ptr
        lda areas+3,x
        sta ptr+1
        lda #0
        sta wrong
        sta wrong+1
        lda ptr+1               ; tiles are in the video chip's own memory
        ldx ptr
        jsr where
        lda PPUDATA             ; its first answer is always late
byte:   lda ptr                 ; the pattern: (low xor high) + high
        eor ptr+1
        clc
        adc ptr+1
        ldy #0
        bit ptr+1               ; $8000 up is the program
        bmi prg
        cmp PPUDATA
        jmp compared
prg:    cmp (ptr),y
compared:
        beq same
        lda wrong
        ora wrong+1
        bne count
        lda ptr
        sta first
        lda ptr+1
        sta first+1
count:  inc wrong
        bne same
        inc wrong+1
same:   inc ptr
        bne end
        inc ptr+1
end:    ldx area
        lda ptr
        cmp areas+4,x
        bne byte
        lda ptr+1
        cmp areas+5,x
        bne byte

        lda wrong
        ora wrong+1
        bne isbad
        lda #<okis
        ldy #>okis
        jsr puts
        jmp after
isbad:  inc failed
        lda #<badis
        ldy #>badis
        jsr puts
        lda wrong
        ldx wrong+1
        jsr hex
        lda #<atis
        ldy #>atis
        jsr puts
        lda first
        ldx first+1
        jsr hex
        lda #<line
        ldy #>line
        jsr puts
after:  lda area
        clc
        adc #6
        tax
        jmp next

done:   lda failed
        bne fail
        lda #<passed
        ldy #>passed
        jsr puts
        lda #$19                ; green
        bne show
fail:   lda #<failis
        ldy #>failis
        jsr puts
        lda #$06                ; red
show:   pha
vblank: bit PPUSTATUS
        bpl vblank
        lda #$3f
        ldx #0
        jsr where
        pla                     ; the backdrop, which is the border too
        sta PPUDATA
        inx
tint:   lda colours,x
        cpx #$10                ; the sprites' copy of the backdrop is the same one
        bne :+
        lda PPUDATA             ; step over it
        jmp :++
:       sta PPUDATA
:       inx
        cpx #32
        bne tint
        lda #0
        sta $2003
        lda #>sprites
        sta $4014
        lda #0
        sta PPUCTRL
        sta PPUSCROLL
        sta PPUSCROLL
        lda #SPRITE_BANK
        sta PPUCTRL
        lda #$1e
        sta PPUMASK
stop:   jmp stop

nmi:    rti

where:  bit PPUSTATUS           ; A is the high byte, X the low
        sta PPUADDR
        stx PPUADDR
        rts

puts:   sta text                ; prints the text at A (low) and Y (high)
        sty text+1
        lda cursor+1
        ldx cursor
        jsr where
        ldy #0
char:   lda (text),y
        beq said
        cmp #13
        bne letter
        lda row                 ; down a line
        clc
        adc #32
        sta row
        sta cursor
        lda row+1
        adc #0
        sta row+1
        sta cursor+1
        ldx cursor
        jsr where
        jmp more
letter: jsr putc
more:   iny
        bne char
said:   rts

putc:   tax
        lda glyphs-32,x
        sta PPUDATA
        inc cursor
        rts

hex:    pha                     ; prints X (high) and A (low)
        txa
        jsr hex2
        pla
hex2:   pha
        lsr a
        lsr a
        lsr a
        lsr a
        jsr digit
        pla
        and #15
digit:  clc
        adc #'0'
        cmp #'9'+1
        bcc putc
        adc #6
        jmp putc

ball:   .byte 135,0,$20,120, 135,0,$60,128      ; behind the white block
        .byte 143,0,$a0,120, 143,0,$e0,128
title:  .byte "NES CARTRIDGE",13,13,0
prgis:  .byte "PROGRAM",0
chris:  .byte "TILES",0
okis:   .byte " OK",13,0
badis:  .byte " BAD ",0
atis:   .byte " FROM ",0
line:   .byte 13,0
passed: .byte 13,"PASS",0
failis: .byte 13,"FAIL",0
areas:  .word prgis,$9000,$fffa
        .word chris,$0400,$1000
        .word chris,$1400,$2000
        .word 0
