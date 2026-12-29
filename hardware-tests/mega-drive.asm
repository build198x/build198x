; Mega Drive: checks that the cartridge's ROM and header are intact, and that
; the Z80 runs, then says so on the screen. build.py adds z80.inc (the Z80's
; labels), its program, the letters, and the pattern from $4000 to ROM_END.

VERSION     equ $a10001
Z80_BUS     equ $a11100
Z80_RESET   equ $a11200
TMSS        equ $a14000
VDATA       equ $c00000
VCTRL       equ $c00004
PSG         equ $c00011
cursor      equ $ff0000         ; where the next character goes in the map
failed      equ $ff0002
first       equ $ff0004
QUESTION    equ $5a
ANSWER      equ $a5             ; the same with its bits flipped

        dc.l    $00fffe00,start
        dcb.l   62,crash
        dc.b    "SEGA MEGA DRIVE "
        dc.b    "(C)198X 2026.DEC"
        dc.b    "BUILD198X CARTRIDGE TEST                        "
        dc.b    "BUILD198X CARTRIDGE TEST                        "
        dc.b    "GM 00000000-00"
        dc.w    0               ; the checksum: Build198x fills it in
        dc.b    "J               "
        dc.l    0,0             ; and where the ROM starts and ends
        dc.l    $00ff0000,$00ffffff
        dcb.b   64," "
        dc.b    "JUE             "

start:  move.w  #$2700,sr       ; no interrupts
        move.b  VERSION,d0      ; later consoles want to see this word first
        andi.b  #15,d0
        beq.s   older
        move.l  #$53454741,TMSS
older:  tst.w   VCTRL
        lea     regs,a0
        moveq   #(regsend-regs)/2-1,d0
setreg: move.w  (a0)+,VCTRL
        dbra    d0,setreg
        lea     quiet,a0
        moveq   #3,d0
hush:   move.b  (a0)+,PSG
        dbra    d0,hush

        move.l  #$40000000,VCTRL        ; clear the video memory
        move.w  #$7fff,d0
clear:  move.w  #0,VDATA
        dbra    d0,clear
        move.l  #$40000010,VCTRL        ; and the scroll positions
        moveq   #39,d0
still:  move.w  #0,VDATA
        dbra    d0,still
        move.l  #$40000000,VCTRL        ; the letters, as tiles from 0
        lea     font,a0
        move.w  #(fontend-font)/2-1,d0
letter: move.w  (a0)+,VDATA
        dbra    d0,letter
        move.l  #$c0000000,VCTRL
        move.w  #0,VDATA        ; black, while it checks
        move.w  #$eee,VDATA     ; white text
        move.w  #$c104,cursor   ; row 2, column 2
        sf      failed
        move.w  #$8144,VCTRL    ; picture on
        lea     title,a1
        bsr     puts

; The ROM, 64 KB at a time. The checking code is in the first part.
        lea     $4000,a3
        move.l  #$4000,d3       ; the offset within the part
        moveq   #0,d5           ; which part this is
part:   lea     partis,a1
        bsr     puts
        move.w  d5,d0
        bsr     digit
        moveq   #0,d4           ; how many bytes are wrong
byte:   move.w  d3,d1           ; the pattern: (low xor high) + high
        lsr.w   #8,d1           ; + part * 32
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
        tst.l   d4
        bne.s   wrong
        bsr     good
        bra.s   next
wrong:  bsr     bad
        move.l  d4,d6
        bsr     hex
        lea     atis,a1
        bsr     puts
        moveq   #0,d6
        move.w  first,d6
        bsr     hex
        lea     line,a1
        bsr     puts
next:   moveq   #0,d3
        addq.w  #1,d5
        cmpa.l  #ROM_END,a3
        bne     part

; The header: where the ROM ends, and the sum of every word after it.
        lea     headis,a1
        bsr     puts
        tst.l   $1a0
        bne.s   nohead
        cmpi.l  #ROM_END-1,$1a4
        bne.s   nohead
        lea     $200,a0
        moveq   #0,d0
sum:    add.w   (a0)+,d0
        cmpa.l  #ROM_END,a0
        bne.s   sum
        cmp.w   $18e,d0
        bne.s   nohead
        bsr     good
        bra.s   sound
nohead: bsr     bad
        lea     line,a1
        bsr     puts

; Copy the Z80's program, start it, and ask it whether it all arrived.
sound:  lea     z80is,a1
        bsr     puts
        move.w  #$100,Z80_BUS
        move.w  #$100,Z80_RESET
        bsr     granted
        lea     z80code,a0
        lea     z80_start,a1
        move.w  #z80end-z80code-1,d0
copy:   move.b  (a0)+,(a1)+
        dbra    d0,copy
        move.w  #0,Z80_RESET
        moveq   #40,d0
hold:   dbra    d0,hold
        move.w  #$100,Z80_RESET
        move.b  #QUESTION,z80_question
        move.w  #0,Z80_BUS
        move.w  #3000,d2        ; about a second
poll:   move.w  #200,d0
pause:  dbra    d0,pause
        bsr     take
        move.b  z80_answer,d1
        move.w  #0,Z80_BUS
        tst.b   d1
        bne.s   said
        dbra    d2,poll
said:   cmpi.b  #ANSWER,d1
        bne.s   noz80
        bsr     good
        bra.s   done
noz80:  bsr     bad
        lea     line,a1
        bsr     puts

done:   tst.b   failed
        bne.s   fail
        lea     passed,a1
        bsr     puts
        move.w  #$080,d0        ; green
        bra.s   show
fail:   lea     failis,a1
        bsr     puts
crash:  move.w  #$00a,d0        ; red
show:   move.l  #$c0000000,VCTRL
        move.w  d0,VDATA
stop:   bra.s   stop

take:   move.w  #$100,Z80_BUS
granted:
        btst    #0,Z80_BUS
        bne.s   granted
        rts

good:   lea     okis,a1
        bra.s   puts
bad:    st      failed
        lea     badis,a1

puts:   moveq   #0,d0           ; prints the text at A1
        move.b  (a1)+,d0
        beq.s   printed
        bsr.s   putc
        bra.s   puts
printed:
        rts

hex:    moveq   #4,d7           ; prints D6 as five digits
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
putc:   move.w  cursor,d1
        cmpi.w  #13,d0
        beq.s   down
        andi.l  #$3fff,d1       ; the map is at $c000
        ori.w   #$4000,d1
        swap    d1
        move.w  #3,d1
        move.l  d1,VCTRL
        subi.w  #32,d0
        move.w  d0,VDATA
        addq.w  #2,cursor
        rts
down:   andi.w  #$ff80,d1       ; the next row, two columns in
        addi.w  #$84,d1
        move.w  d1,cursor
        rts

regs:   dc.w    $8004,$8104,$8230,$8300,$8407,$8578,$8700,$8a00,$8b00
        dc.w    $8c81,$8d3f,$8f02,$9001,$9100,$9200
regsend:
quiet:  dc.b    $9f,$bf,$df,$ff
title:  dc.b    "MEGA DRIVE CARTRIDGE",13,13,0
partis: dc.b    "PART ",0
headis: dc.b    "HEADER",0
z80is:  dc.b    "Z80",0
okis:   dc.b    " OK",13,0
badis:  dc.b    " BAD ",0
atis:   dc.b    " FROM ",0
line:   dc.b    13,0
passed: dc.b    13,"PASS",0
failis: dc.b    13,"FAIL",0
        even
