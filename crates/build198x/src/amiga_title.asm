; Shows a picture on an Amiga and ends, leaving it up while AmigaDOS loads the
; next program. amiga_title.rs holds these bytes, fills in the settings at the end
; and puts the picture's bitplanes after them.
;
;   asm198x --dialect vasm amiga_title.asm -o amiga_title.bin
;
; The screen belongs to Intuition, so the system keeps working behind it. Nothing
; closes it: the program that follows puts up its own display. If it can't be
; opened, there is no picture.

start:  movem.l d2-d7/a2-a6,-(sp)
        move.l  4.w,a6
        lea     intname(pc),a1
        moveq   #0,d0
        jsr     -552(a6)                ; OpenLibrary
        move.l  d0,d7
        beq     done
        lea     gfxname(pc),a1
        moveq   #0,d0
        jsr     -552(a6)                ; OpenLibrary
        move.l  d0,d6
        beq     done

        move.l  d7,a6
        lea     newscr(pc),a0
        jsr     -198(a6)                ; OpenScreen
        tst.l   d0
        beq     done
        move.l  d0,a4
        move.l  d6,a6
        lea     44(a4),a0               ; its ViewPort
        lea     colours(pc),a1
        moveq   #32,d0
        jsr     -192(a6)                ; LoadRGB4

        move.l  4.w,a6                  ; an empty mouse pointer
        moveq   #12,d0
        move.l  #$10002,d1              ; chip memory, cleared
        jsr     -198(a6)                ; AllocMem
        move.l  d0,d5
        beq.s   draw
        move.l  d7,a6
        lea     newwin(pc),a0
        move.l  a4,30(a0)               ; on our screen
        jsr     -204(a6)                ; OpenWindow
        tst.l   d0
        beq.s   draw
        move.l  d0,a0
        move.l  d5,a1
        moveq   #1,d0
        moveq   #16,d1
        moveq   #0,d2
        moveq   #0,d3
        jsr     -270(a6)                ; SetPointer

draw:   move.l  d6,a6
        jsr     -228(a6)                ; WaitBlit: the window may still be clearing
        lea     picture(pc),a0
        lea     192(a4),a2              ; the screen's bitplanes
        move.w  planes(pc),d4
plane:  move.l  (a2)+,a1
        move.w  rows(pc),d3
row:    move.l  a1,a3
        move.w  longs(pc),d2
long:   move.l  (a0)+,(a3)+
        dbra    d2,long
        adda.w  184(a4),a1              ; its bytes in a row
        dbra    d3,row
        dbra    d4,plane

done:   movem.l (sp)+,d2-d7/a2-a6
        moveq   #0,d0
        rts

intname: dc.b   'intuition.library',0
gfxname: dc.b   'graphics.library',0
        even

newwin: dc.w    0,0
winsize: dc.w   0,0
        dc.b    0,1
        dc.l    0
        dc.l    $31840                  ; borderless, active, no menus, no redrawing
        dc.l    0,0,0,0,0
        dc.w    0,0,0,0
        dc.w    15                      ; a custom screen

; From here on, amiga_title.rs fills it in.
newscr: dc.w    0,0
        dc.w    0,0,0                   ; width, height, depth
        dc.b    0,1
        dc.w    0                       ; the mode
        dc.w    $10f                    ; a custom screen with no title bar
        dc.l    0,0,0,0
planes: dc.w    0                       ; each of these is one less
rows:   dc.w    0
longs:  dc.w    0
colours: ds.w   32
picture:
