; Fills bank 7 from a +3 disk without +3DOS, whose workspace is in that bank,
; then starts the program. BASIC calls `start` once +3DOS has loaded the rest.
;
; It reads whole sectors, one command each, from side 0 of drive A. A sector
; that fails turns the border red and is tried again for as long as it takes,
; so a disk put back or a head that recovers carries on loading.
;
; Commands and status bits: NEC uPD765A data sheet. Ports: ZX Spectrum +3
; manual, chapter 8 part 23. The build fills in the values marked `set`.

STATUS  equ $2f                 ; high byte of the main status register's port
DATA    equ $3f                 ; high byte of the data register's port
BANK678 equ $5b67               ; the last value sent to port $1ffd

start:  di                      ; the ROM's interrupt writes to bank 7
        ld bc,$7ffd
        ld a,$17                ; bank 7 at $c000
        out (c),a
        ld b,$1f
        ld a,(BANK678)
        or $08                  ; motor on
        out (c),a
        ld hl,$c000             ; set: where the block goes
seek:   ld a,$0f                ; SEEK
        call send
        xor a                   ; drive A, side 0
        call send
        ld a,(track)
        call send
        call arrive
read:   push hl
        ld hl,command
        ld d,9
next:   ld a,(hl)
        inc hl
        call send
        dec d
        jr nz,next
        ld a,$80                ; no result yet
        ld (result),a
        pop hl
        push hl
        ld bc,STATUS*256+$fd
        ld de,STATUS*256+DATA
        xor a                   ; 256 pairs of bytes
; A byte comes every 113 T-states. This takes 53 for each, which leaves room
; for the display to hold it up when the routine is below $8000.
first:  db $ed,$70              ; in f,(c)
        jp p,first
        ld b,e
        ini
        ld b,d
second: db $ed,$70              ; in f,(c)
        jp p,second
        ld b,e
        ini
        ld b,d
        dec a
        jp nz,first
        push hl
        call results
        ld hl,result
        ld a,(hl)
        and $98                 ; ST0: invalid, equipment check, not ready
        inc hl
        ld b,(hl)               ; ST1: any error but end of cylinder, which a
        res 7,b                 ; read ends with when nothing sends TC
        or b
        inc hl
        or (hl)                 ; ST2: any error
        pop hl
        pop de                  ; where this sector went
        jr z,good
        ex de,hl
        ld a,2                  ; red
        out ($fe),a
        ld a,$07                ; RECALIBRATE
        call send
        xor a
        call send
        call arrive
        jr seek
good:   ld a,0                  ; set: the border's colour
        out ($fe),a
        ld de,count
        ld a,(de)
        dec a
        ld (de),a
        jr z,done
        ld a,(sector)
        inc a
        cp 10
        jr c,same
        ld a,(track)
        inc a
        ld (track),a
        ld a,1
same:   ld (sector),a
        ld (final),a
        dec a
        jp z,seek
        jp read

done:   ld a,(BANK678)          ; the ROM can't time the motor out any more
        and $f7
        ld (BANK678),a
        ld bc,$1ffd
        out (c),a
        ld b,$7f
        ld a,$10                ; bank 0
        out (c),a
        jp 0                    ; set: the program's entry

; Wait for a SEEK or RECALIBRATE, then for the head to settle.
arrive: push hl
moving: ld a,$08                ; SENSE INTERRUPT STATUS
        call send
        call results
        ld a,(result)
        add a,a                 ; bit 7 set: not there yet
        jr c,moving
        pop hl
        ld bc,4096              ; 30 ms
settle: dec bc
        ld a,b
        or c
        jr nz,settle
        ret

; Keep what the controller has to say.
results:
        ld hl,result
more:   call ready
        ret p
        ld b,DATA
        ini
        jr more

; Send A.
send:   push af
        call ready
        pop af
        ld b,DATA
        out (c),a
        ret

; Wait until the controller is ready. The sign flag is set if it has a byte
; to give. It needs 12 microseconds before the status can be trusted.
ready:  ld b,6
pause:  djnz pause
        ld bc,STATUS*256+$fd
wait:   in a,(c)
        add a,a
        jr nc,wait
        ret

count:   db 0                   ; set: how many sectors
command: db $46,0               ; READ DATA, MFM; drive A, side 0
track:   db 0,0                 ; set: track; head 0
sector:  db 1,2                 ; set: sector; 512 bytes
final:   db 1,$2a,$ff           ; set: last sector, the same; gap; unused
result:  ds 7
