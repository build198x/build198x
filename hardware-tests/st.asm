; Atari ST: checks that a program's data arrived intact, then says so on the
; screen. build.py adds `title` and the pattern, at `data`.
;
; The addresses below are absolute, so this only works if TOS relocated it.

        section text
start:  move.w  #4,-(sp)                ; Getrez: 2 is a monochrome monitor
        trap    #14
        addq.l  #2,sp
        move.w  d0,rez
        moveq   #0,d0                   ; black, while it checks
        bsr     back
        moveq   #3,d3                   ; white text: colour 3 in medium
        bsr     white                   ; resolution, 15 in low
        moveq   #15,d3
        bsr     white
        move.l  #title,d0
        bsr     puts

        lea     data,a3
        moveq   #0,d5                   ; which 64 KB part this is
part:   move.l  #partis,d0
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
        cmpa.l  #dataend,a3
        beq.s   ended
        cmpi.l  #$10000,d3
        bne.s   byte
ended:  tst.l   d4
        bne.s   wrong
        move.l  #okis,d0
        bsr     puts
        bra.s   next
wrong:  st      failed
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
        bsr     puts
next:   addq.w  #1,d5
        cmpa.l  #dataend,a3
        bne     part

        tst.b   failed
        bne.s   bad
        move.l  #passed,d0
        bsr     puts
        move.w  #$070,d0                ; green
        bra.s   show
bad:    move.l  #failis,d0
        bsr     puts
        move.w  #$700,d0                ; red
show:   bsr     back
stop:   bra.s   stop

back:   moveq   #0,d3                   ; colour 0 is the border too
        bra.s   colour
white:  move.w  #$777,d0
colour: cmpi.w  #2,rez                  ; monochrome has no colours to set
        beq.s   plain
        move.w  d0,-(sp)
        move.w  d3,-(sp)
        move.w  #7,-(sp)                ; Setcolor
        trap    #14
        addq.l  #6,sp
plain:  rts

puts:   move.l  d0,-(sp)
        move.w  #9,-(sp)                ; Cconws
        trap    #1
        addq.l  #6,sp
        rts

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
putc:   move.w  d0,-(sp)
        move.w  #2,-(sp)                ; Cconout
        trap    #1
        addq.l  #4,sp
        rts

        section data
partis: dc.b    'PART ',0
okis:   dc.b    ' OK',13,10,0
badis:  dc.b    ' BAD ',0
atis:   dc.b    ' FROM ',0
line:   dc.b    13,10,0
passed: dc.b    13,10,'PASS',13,10,0
failis: dc.b    13,10,'FAIL',13,10,0
