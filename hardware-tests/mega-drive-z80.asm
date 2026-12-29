; Mega Drive: the Z80's program. It checks that the pattern after it arrived
; intact, answers the 68000, then beeps. build.py adds the pattern at PATTERN.

PSG     equ $7f11               ; the simple sound chip, as the Z80 sees it
PATTERN equ $0200

        org 0
start:  di
        ld sp,$2000             ; the stack works down from the top
wait:   ld a,(question)
        or a
        jr z,wait
        ld c,a
        ld hl,PATTERN
byte:   ld a,l                  ; the pattern: (low xor high) + high
        xor h
        add a,h
        cp (hl)
        jr nz,wrong
        inc hl
        ld a,h
        cp LIMIT/256
        jr nz,byte
        ld a,c
        cpl                     ; the right answer: the question, bits flipped
        ld (answer),a
        ld a,$8e                ; 440 Hz
        ld (PSG),a
        ld a,$0f
        ld (PSG),a
        ld a,$90
        ld (PSG),a
        ld b,4                  ; for about two seconds
long:   ld de,0
beep:   dec de
        ld a,d
        or e
        jr nz,beep
        djnz long
        ld a,$9f
        ld (PSG),a
stop:   jr stop
wrong:  ld a,1
        ld (answer),a
        jr stop

question: db 0                  ; the 68000 writes this one
answer: db 0                    ; and reads this one
