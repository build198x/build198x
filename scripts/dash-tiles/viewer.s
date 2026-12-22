.segment "HEADER"
.byte "NES", $1a, 1, 1, 0, 0
.res 8, 0

.segment "CODE"
reset:
    sei
    cld
    ldx #$ff
    txs
    lda #0
    sta $2000
    sta $2001
    bit $2002
wait_first_vblank:
    bit $2002
    bpl wait_first_vblank
wait_second_vblank:
    bit $2002
    bpl wait_second_vblank

    lda #$3f
    sta $2006
    lda #0
    sta $2006
    ldx #0
load_palette:
    lda palettes,x
    sta $2007
    inx
    cpx #32
    bne load_palette

    lda #$20
    sta $2006
    lda #0
    sta $2006
.repeat 4, page
    ldx #0
:
    lda nametable + page * 256,x
    sta $2007
    inx
    bne :-
.endrepeat
    ldx #0
load_oam:
    lda oam,x
    sta $0200,x
    inx
    bne load_oam
    lda #0
    sta $2003
    lda #2
    sta $4014

    ; Restore scroll after writes through PPUADDR.
    bit $2002
    lda #0
    sta $2005
    sta $2005
    lda #$08
    sta $2000
    lda #$1e
    sta $2001
hold:
    jmp hold

palettes: .incbin "art.pal"
nametable: .incbin "screen.nam"
oam: .incbin "sprites.oam"

.segment "VECTORS"
.word reset, reset, reset

.segment "CHR"
.incbin "art.chr"
