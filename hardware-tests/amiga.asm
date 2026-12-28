; Amiga: checks that a program's data arrived intact, then says so on the
; screen. build.py adds `title`, `font` and the pattern, in four parts.
;
; It draws its own screen, so it looks the same from every Kickstart. Every
; address is absolute, so it only works if AmigaDOS relocated it.

        section text,code
start:  move.l  4.w,a6
        lea     gfxname,a1
        moveq   #0,d0
        jsr     -552(a6)                ; OpenLibrary
        tst.l   d0
        beq.s   setup
        move.l  d0,a6
        suba.l  a1,a1
        jsr     -222(a6)                ; LoadView: no picture
        jsr     -270(a6)                ; WaitTOF, twice for interlace
        jsr     -270(a6)
setup:  move.l  #screen,d0
        lea     plane,a0
        move.w  d0,6(a0)
        swap    d0
        move.w  d0,2(a0)
        lea     $dff000,a4
        move.w  #$0020,$96(a4)          ; no sprites
        move.l  #copper,$80(a4)
        move.w  d0,$88(a4)              ; start this copper list
        move.w  #$8380,$96(a4)

        lea     screen+40*8+2,a5
        move.l  #title,d0
        bsr     puts
        lea     parts,a2
        moveq   #0,d5                   ; which part this is
part:   movea.l (a2)+,a3
        move.l  #partis,d0
        bsr     puts
        move.w  d5,d0
        bsr     digit
        moveq   #0,d3                   ; the offset within the part
        moveq   #0,d4                   ; how many bytes are wrong
byte:   move.w  d3,d1                   ; the pattern: (low xor high) + high
        lsr.w   #8,d1                   ; + part * 32
        move.w  d3,d0
        eor.b   d1,d0
        add.b   d1,d0
        move.w  d5,d1
        lsl.w   #5,d1
        add.b   d1,d0
        cmp.b   (a3)+,d0
        beq.s   same
        tst.l   d4
        bne.s   count
        move.w  d3,first
count:  addq.l  #1,d4
same:   addq.l  #1,d3
        cmpi.l  #$10000,d3
        bne.s   byte
        move.l  #okis,d0
        tst.l   d4
        beq.s   next
        st      failed
        move.l  #badis,d0
        bsr     puts
        move.l  d4,d6
        bsr     hex
        move.l  #atis,d0
        bsr     puts
        moveq   #0,d6
        move.w  first,d6
        bsr     hex
        move.l  #line,d0
next:   bsr     puts
        addq.w  #1,d5
        cmpi.w  #4,d5
        bne     part

        move.l  #passed,d0
        move.w  #$0a0,d1                ; green
        tst.b   failed
        beq.s   show
        move.l  #failis,d0
        move.w  #$c00,d1                ; red
show:   move.w  d1,back+2
        bsr     puts
stop:   bra.s   stop

puts:   movea.l d0,a1
char:   moveq   #0,d0
        move.b  (a1)+,d0
        beq.s   said
        cmpi.b  #13,d0
        beq.s   down
        bsr     putc
        bra.s   char
down:   move.l  a5,d0                   ; the start of the next line, two in
        subi.l  #screen,d0
        divu    #40*9,d0
        mulu    #40*9,d0
        addi.l  #screen+40*9+40*8+2,d0
        movea.l d0,a5
        bra.s   char
said:   rts

hex:    moveq   #4,d7                   ; prints D6 as five digits
hexed:  move.l  d6,d0
        move.w  d7,d1
        lsl.w   #2,d1
        lsr.l   d1,d0
        bsr.s   digit
        dbra    d7,hexed
        rts

digit:  andi.w  #15,d0
        addi.w  #'0',d0
        cmpi.w  #'9',d0
        bls.s   putc
        addq.w  #7,d0
putc:   andi.w  #$ff,d0                 ; seven rows from the font
        subi.w  #32,d0
        lsl.w   #3,d0
        lea     font,a0
        adda.w  d0,a0
        moveq   #0,d0
rows:   move.b  (a0)+,(a5,d0.w)
        addi.w  #40,d0
        cmpi.w  #7*40,d0
        bne.s   rows
        addq.l  #1,a5
        rts

        section words,data
gfxname: dc.b   'graphics.library',0
partis: dc.b    'PART ',0
okis:   dc.b    ' OK',13,0
badis:  dc.b    ' BAD ',0
atis:   dc.b    ' FROM ',0
line:   dc.b    13,0
passed: dc.b    13,'PASS',0
failis: dc.b    13,'FAIL',0
        even
parts:  dc.l    part0,part1,part2,part3

        section list,data_c
copper: dc.w    $1fc,0,$106,$0c00,$10c,$0011   ; as an older Amiga, on an AGA one
        dc.w    $08e,$2c81,$090,$f4c1,$092,$0038,$094,$00d0
        dc.w    $100,$1200,$102,0,$104,0,$108,0,$10a,0
        dc.w    $142,0,$14a,0,$152,0,$15a,0     ; clear what the mouse pointer left
        dc.w    $162,0,$16a,0,$172,0,$17a,0
plane:  dc.w    $0e0,0,$0e2,0
back:   dc.w    $180,0,$182,$fff
        dc.w    $ffff,$fffe

        section picture,bss_c
screen: ds.b    40*256

        section flags,bss
first:  ds.w    1
failed: ds.b    1
