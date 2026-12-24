; Checks that a program's data arrived intact, then says so on the screen.
; build.py puts a machine's own file in front of this one. That file supplies
; `putc`, `page`, `good` and `bad`, and build.py adds `title`, `areais` and
; `areas`.
;
; Each area is filled with a pattern worked out from its address and bank, so a
; byte that is wrong, missing or in the wrong place shows up.

check:  ld ix,areas
        ld hl,title
        call puts
area:   ld a,(ix+0)             ; $ff ends the list
        cp $ff
        jr z,done
        ld hl,areais
        call puts
        ld a,(ix+0)
        add a,'0'
        call putc
        ld a,(ix+0)
        call page
        ld l,(ix+1)
        ld h,(ix+2)
        ld e,(ix+3)
        ld d,(ix+4)
        ld bc,0                 ; how many bytes are wrong
byte:   ld a,(ix+0)             ; the pattern: (low xor high) + high + bank * 32
        rrca
        rrca
        rrca
        add a,h
        push de
        ld e,a
        ld a,l
        xor h
        add a,e
        pop de
        cp (hl)
        jr z,same
        ld a,b
        or c
        jr nz,count
        ld (first),hl
count:  inc bc
same:   inc hl
        dec de
        ld a,d
        or e
        jr nz,byte
        push bc
        xor a
        call page
        pop bc
        ld a,b
        or c
        ld hl,okis
        jr z,say
        ld a,1
        ld (failed),a
        push bc
        ld hl,badis
        call puts
        pop hl
        call puthex
        ld hl,atis
        call puts
        ld hl,(first)
        call puthex
        ld hl,line
say:    call puts
        ld de,5
        add ix,de
        jr area

done:   ld a,(failed)
        or a
        jr nz,wrong
        ld hl,passed
        call puts
        call good
stop:   jr stop
wrong:  ld hl,failis
        call puts
        call bad
        jr stop

puts:   ld a,(hl)
        or a
        ret z
        push hl
        call putc
        pop hl
        inc hl
        jr puts

puthex: push hl                 ; prints HL
        ld a,h
        call hex2
        pop hl
        ld a,l
hex2:   push af
        rrca
        rrca
        rrca
        rrca
        call digit
        pop af
digit:  and 15
        add a,'0'
        cp '9'+1
        jr c,out1
        add a,7
out1:   jp putc

failed: db 0
first:  dw 0
okis:   db ' OK',13,0
badis:  db ' BAD ',0
atis:   db ' FROM ',0
line:   db 13,0
passed: db 13,'PASS',13,0
failis: db 13,'FAIL',13,0
