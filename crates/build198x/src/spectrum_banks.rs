//! The Spectrum 128K's extra RAM banks, for the tape and +3 disk masters: which
//! blocks a loader can place, and the machine code that places them.
//!
//! Every bank appears at 49152. The ROMs have two claims on bank 7:
//!
//! - On a +2A and +3 the interrupt routine counts the disk motor down in the
//!   byte at `$E600`, lowering it whenever it isn't zero, even with no drive.
//! - +3DOS keeps its workspace above the second screen and needs bank 7
//!   switched in for every call (*ZX Spectrum +3* manual, part 27).
//!
//! So data beyond the second screen is put in place last, with interrupts off.

use crate::basic::Error;

/// Where a bank appears when it is paged in.
pub const BANK_START: u16 = 49152;
/// One past the second screen's attributes. Watched in MAME 0.289, +3DOS
/// neither reads nor writes bank 7 below this while it loads files.
const WORKSPACE: u32 = 0xdb00;
/// The motor countdown in bank 7.
const MOTOR_COUNT: u16 = 0xe600;
/// The value that pages bank 0 in, with the 48K BASIC ROM.
const BANK_0: u8 = 0x10;

/// A block for one of the 128K's RAM banks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bank<'a> {
    /// The bank: 0, 1, 3, 4, 6 or 7.
    pub number: u8,
    /// Where the block goes while its bank is paged in, 49152 or above.
    pub address: u16,
    /// The block.
    pub bytes: &'a [u8],
}

impl Bank<'_> {
    fn start(&self) -> u32 {
        u32::from(self.address)
    }

    fn end(&self) -> u32 {
        self.start()
            .saturating_add(u32::try_from(self.bytes.len()).unwrap_or(u32::MAX))
    }

    /// Whether the block takes over the ROMs' part of bank 7, so must go in
    /// last. The program then starts with interrupts off.
    #[must_use]
    pub fn takes_over(&self) -> bool {
        self.number == 7 && self.end() > WORKSPACE
    }
}

/// Banks in the order a loader fills them: the extra banks, then bank 0, which
/// a disk loader borrows for the others, then a bank 7 that takes over.
pub(crate) struct Plan<'a> {
    pub(crate) extra: Vec<Bank<'a>>,
    pub(crate) zero: Option<Bank<'a>>,
    pub(crate) last: Option<Bank<'a>>,
}

/// Check the banks against each other and against the CODE, `code` being its
/// first address and one past its last.
pub(crate) fn plan<'a>(banks: &[Bank<'a>], code: (u32, u32)) -> Result<Plan<'a>, Error> {
    let mut plan = Plan {
        extra: Vec::new(),
        zero: None,
        last: None,
    };
    let mut seen = [false; 8];
    let mut banks = banks.to_vec();
    banks.sort_by_key(|bank| bank.number);
    for bank in banks {
        let number = bank.number;
        match number {
            2 | 5 => {
                return Err(Error::argument(format!(
                    "bank {number} is always in view, at {}; put its bytes in the CODE",
                    if number == 5 { 16384 } else { 32768 }
                )));
            }
            0..=7 => {}
            _ => return Err(Error::argument(format!("bank {number} is not 0–7"))),
        }
        if std::mem::replace(&mut seen[usize::from(number)], true) {
            return Err(Error::argument(format!("bank {number} given twice")));
        }
        if bank.bytes.is_empty() {
            return Err(Error::input(0, format!("bank {number}'s block is empty")));
        }
        if bank.address < BANK_START || bank.end() > 0x1_0000 {
            return Err(Error::build(format!(
                "bank {number}'s block occupies {}–{}; a bank is {BANK_START}–65535",
                bank.address,
                bank.end() - 1
            )));
        }
        if number == 0 {
            if bank.start() < code.1 && code.0 < bank.end() {
                return Err(Error::build(format!(
                    "bank 0's block at {} overlaps the CODE, which ends at {}",
                    bank.address,
                    code.1 - 1
                )));
            }
            plan.zero = Some(bank);
        } else if bank.takes_over() {
            plan.last = Some(bank);
        } else {
            plan.extra.push(bank);
        }
    }
    Ok(plan)
}

impl Plan<'_> {
    /// On a disk, a bank 7 that goes in last waits in bank 0 until then, so
    /// nothing else may be there.
    pub(crate) fn check_disk(&self, code: (u32, u32)) -> Result<(), Error> {
        let Some(last) = self.last else {
            return Ok(());
        };
        let zero = self.zero.map(|zero| (zero.start(), zero.end()));
        for (what, range) in [("the CODE", Some(code)), ("bank 0's block", zero)] {
            if range.is_some_and(|(start, end)| start < last.end() && last.start() < end) {
                return Err(Error::build(format!(
                    "from a disk, bank 7's block waits in bank 0 at {}–{} until the last moment, and {what} is there too; move one of them, or end bank 7's block by {}",
                    last.start(),
                    last.end() - 1,
                    WORKSPACE - 1
                )));
            }
        }
        Ok(())
    }
}

/// Start a program whose bank 7 came from tape: stop interrupts, put back the
/// byte the motor countdown may have changed, and jump to `entry`.
pub(crate) fn tape_starter(last: &Bank<'_>, entry: u16) -> Vec<u8> {
    let mut code = vec![0xf3]; // di
    let offset = usize::from(MOTOR_COUNT).checked_sub(usize::from(last.address));
    if let Some(&byte) = offset.and_then(|offset| last.bytes.get(offset)) {
        code.extend([0x01, 0xfd, 0x7f]); // ld bc,$7ffd
        code.extend([0x3e, BANK_0 | 7, 0xed, 0x79]); // ld a,bank 7: out (c),a
        code.extend([0x3e, byte, 0x32]); // ld a,byte: ld (countdown),a
        code.extend(MOTOR_COUNT.to_le_bytes());
        code.extend([0x3e, BANK_0, 0xed, 0x79]); // ld a,bank 0: out (c),a
    }
    code.push(0xc3); // jp entry
    code.extend(entry.to_le_bytes());
    code
}

/// The routines a disk loader calls, and where.
pub(crate) struct Pager {
    pub(crate) bytes: Vec<u8>,
    /// Turns +3DOS's cache off, when bank 1 is wanted.
    pub(crate) cache_off: Option<u16>,
    /// Moves each extra bank out of bank 0, in the plan's order.
    pub(crate) extra: Vec<u16>,
    /// Moves bank 7 out of bank 0 and starts the program.
    pub(crate) last: Option<u16>,
}

/// Assemble the routines to run at `origin`. Their length doesn't depend on
/// it. A disk loader needs them because +3 BASIC always loads into bank 0.
pub(crate) fn pager(plan: &Plan<'_>, origin: u16, entry: u16) -> Pager {
    let mut pager = Pager {
        bytes: Vec::new(),
        cache_off: None,
        extra: Vec::new(),
        last: None,
    };
    if plan.extra.is_empty() && plan.last.is_none() {
        return pager;
    }
    let here = |bytes: &[u8]| origin.wrapping_add(u16::try_from(bytes.len()).unwrap_or(u16::MAX));
    // Copy E pages at HL from bank 0 to the bank whose port value is in D.
    pager.bytes.extend([
        0x01, 0xfd, 0x7f, // ld bc,$7ffd
        0x7e, // copy: ld a,(hl)
        0xed, 0x51, // out (c),d
        0x77, // ld (hl),a
        0x3e, BANK_0, // ld a,bank 0
        0xed, 0x79, // out (c),a
        0x2c, // inc l
        0x20, 0xf5, // jr nz,copy
        0x24, // inc h
        0x1d, // dec e
        0x20, 0xf1, // jr nz,copy
        0xc9, // ret
    ]);
    if plan.extra.iter().any(|bank| bank.number == 1) {
        pager.cache_off = Some(here(&pager.bytes));
        pager.bytes.extend(CACHE_OFF);
    }
    let copy = |bytes: &mut Vec<u8>, bank: &Bank<'_>| {
        let first = bank.address.to_be_bytes()[0];
        let last = u8::try_from((bank.end() - 1) >> 8).unwrap_or(u8::MAX);
        bytes.push(0xf3); // di
        bytes.extend([0x16, BANK_0 | bank.number]); // ld d,bank
        bytes.extend([0x1e, last - first + 1]); // ld e,pages
        bytes.extend([0x21, 0, first]); // ld hl,first page
        bytes.push(0xcd); // call copy
        bytes.extend(origin.to_le_bytes());
    };
    for bank in &plan.extra {
        pager.extra.push(here(&pager.bytes));
        copy(&mut pager.bytes, bank);
        pager.bytes.extend([0xfb, 0xc9]); // ei: ret
    }
    if let Some(bank) = &plan.last {
        pager.last = Some(here(&pager.bytes));
        copy(&mut pager.bytes, bank);
        // The ROM can no longer time the motor out, so stop it now.
        pager.bytes.extend([
            0x3a, 0x67, 0x5b, // ld a,(BANK678)
            0xe6, 0xf7, // and motor off
            0x32, 0x67, 0x5b, // ld (BANK678),a
            0x01, 0xfd, 0x1f, // ld bc,$1ffd
            0xed, 0x79, // out (c),a
            0xc3, // jp entry
        ]);
        pager.bytes.extend(entry.to_le_bytes());
    }
    pager
}

/// Give the program bank 1, where +3DOS keeps 4K of cache: call DOS SET 1346
/// with no cache and the smallest RAM disk. That erases the RAM disk. It fails
/// only if a file is open there, and none can be.
const CACHE_OFF: [u8; 62] = [
    0xf3, // di
    0x3a, 0x5c, 0x5b, // ld a,(BANKM)
    0xf5, // push af
    0xe6, 0xef, // and ROM 0 or 2
    0xf6, 0x07, // or bank 7
    0x01, 0xfd, 0x7f, // ld bc,$7ffd
    0x32, 0x5c, 0x5b, // ld (BANKM),a
    0xed, 0x79, // out (c),a
    0x3a, 0x67, 0x5b, // ld a,(BANK678)
    0xf5, // push af
    0xf6, 0x04, // or ROM 2 or 3
    0x01, 0xfd, 0x1f, // ld bc,$1ffd
    0x32, 0x67, 0x5b, // ld (BANK678),a
    0xed, 0x79, // out (c),a
    0xfb, // ei
    0x11, 0x00, 0x00, // ld de,no cache
    0x21, 0x04, 0x00, // ld hl,RAM disk of 4 sectors
    0xcd, 0x3f, 0x01, // call DOS SET 1346
    0xf3, // di
    0xf1, // pop af
    0x01, 0xfd, 0x1f, // ld bc,$1ffd
    0x32, 0x67, 0x5b, // ld (BANK678),a
    0xed, 0x79, // out (c),a
    0xf1, // pop af
    0x01, 0xfd, 0x7f, // ld bc,$7ffd
    0x32, 0x5c, 0x5b, // ld (BANKM),a
    0xed, 0x79, // out (c),a
    0xfb, // ei
    0xc9, // ret
];

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: (u32, u32) = (32768, 40000);

    fn bank(number: u8, address: u16, bytes: &[u8]) -> Bank<'_> {
        Bank {
            number,
            address,
            bytes,
        }
    }

    #[test]
    fn banks_that_cannot_be_loaded_are_refused() {
        let full = [0; 16384];
        let refuses = |banks: &[Bank<'_>]| plan(banks, CODE).is_err();
        for number in [2, 5, 8, 255] {
            assert!(refuses(&[bank(number, 49152, &full)]), "bank {number}");
        }
        assert!(refuses(&[bank(1, 49152, &[])]));
        assert!(refuses(&[bank(1, 49151, &[1])]));
        assert!(refuses(&[bank(1, 49153, &full)]));
        assert!(refuses(&[bank(1, 49152, &[1]), bank(1, 50000, &[1])]));
        for number in [0, 1, 3, 4, 6, 7] {
            assert!(!refuses(&[bank(number, 49152, &full)]), "bank {number}");
        }
    }

    #[test]
    fn bank_0_cannot_overlap_the_code() {
        let code = (32768, 50000);
        assert!(plan(&[bank(0, 49999, &[1])], code).is_err());
        assert!(plan(&[bank(0, 50000, &[1])], code).is_ok());
    }

    #[test]
    fn only_a_bank_7_past_the_second_screen_goes_last() {
        let screen = [0; 6912];
        let more = [0; 6913];
        assert!(!bank(7, 49152, &screen).takes_over());
        assert!(bank(7, 49152, &more).takes_over());
        assert!(!bank(6, 49152, &more).takes_over());
    }

    #[test]
    fn a_disk_needs_room_in_bank_0_for_bank_7() {
        let full = [0; 16384];
        let check = |banks: &[Bank<'_>], code| plan(banks, code).unwrap().check_disk(code);
        assert!(check(&[bank(7, 49152, &full)], CODE).is_ok());
        assert!(check(&[bank(7, 49152, &full)], (32768, 49153)).is_err());
        assert!(check(&[bank(7, 49152, &full), bank(0, 60000, &[1])], CODE).is_err());
        assert!(check(&[bank(7, 60000, &[1])], (32768, 60000)).is_ok());
        assert!(
            check(&[bank(7, 49152, &full[..6912])], (32768, 65536)).is_ok(),
            "the second screen alone can go in early"
        );
    }

    #[test]
    fn the_starter_puts_back_the_countdown_only_if_the_block_holds_it() {
        let mut bytes = [0; 16384];
        bytes[0x2600] = 0xa7;
        let starter = tape_starter(&bank(7, 49152, &bytes), 0x8000);
        assert!(
            starter
                .windows(5)
                .any(|w| w == [0x3e, 0xa7, 0x32, 0x00, 0xe6])
        );
        assert_eq!(
            tape_starter(&bank(7, 0xe601, &[1]), 0x8000),
            [0xf3, 0xc3, 0x00, 0x80]
        );
    }

    #[test]
    fn the_pager_is_the_same_length_wherever_it_runs() {
        let full = [0; 16384];
        let banks = [1, 3, 4, 6, 7].map(|number| bank(number, 49152, &full));
        let plan = plan(&banks, CODE).unwrap();
        let (low, high) = (pager(&plan, 0, 1), pager(&plan, 0x9000, 0x8000));
        assert_eq!(low.bytes.len(), high.bytes.len());
        assert_eq!(high.extra.len(), 4);
        assert!(high.cache_off.is_some() && high.last.is_some());
        let first = usize::from(high.extra[0] - 0x9000);
        assert_eq!(
            high.bytes[first..first + 13],
            [
                0xf3, 0x16, 0x11, 0x1e, 0x40, 0x21, 0x00, 0xc0, 0xcd, 0x00, 0x90, 0xfb, 0xc9
            ]
        );
    }
}
