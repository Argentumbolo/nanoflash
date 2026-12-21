// Command bytes and answers from Atmel's application notes AVR061, AVR068 and AVR109, and from
// observing avrdude (GPL-2.0-or-later) and the Arduino bootloaders (Optiboot, ATmegaBOOT, the
// wiring bootloader, Caterina); behaviour references only, no code is taken from any of them.

//! The AVR chips the bootloaders flash: what their signature says about the flash.

use crate::Dialect;

/// An AVR chip, found by the signature its bootloader reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chip {
    /// The name, as the datasheet and `boards.txt` spell it.
    pub name: &'static str,
    /// The three signature bytes, vendor first.
    pub signature: [u8; 3],
    /// The size of the flash, in bytes.
    pub flash_size: u64,
    /// The size of a flash page, in bytes: what a bootloader programs at a time.
    pub page_size: u64,
}

/// The chips of the supported boards: the Uno and the Nano, the Mega 2560, the Leonardo and the
/// Micro, and the Nano Every.
pub const CHIPS: [Chip; 4] = [
    Chip {
        name: "atmega328p",
        signature: [0x1E, 0x95, 0x0F],
        flash_size: 0x8000,
        page_size: 0x80,
    },
    Chip {
        name: "atmega2560",
        signature: [0x1E, 0x98, 0x01],
        flash_size: 0x4_0000,
        page_size: 0x100,
    },
    Chip {
        name: "atmega32u4",
        signature: [0x1E, 0x95, 0x87],
        flash_size: 0x8000,
        page_size: 0x80,
    },
    Chip {
        name: "atmega4809",
        signature: [0x1E, 0x96, 0x51],
        flash_size: 0xC000,
        page_size: 0x80,
    },
];

/// The chip with this signature, if it is one of the supported chips.
pub fn from_signature(signature: [u8; 3]) -> Option<&'static Chip> {
    CHIPS.iter().find(|chip| chip.signature == signature)
}

/// The chip whose addressing and erase rules the dialect implements.
pub(crate) fn expected_chip(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::Stk500v1 => "atmega328p",
        Dialect::Stk500v2 => "atmega2560",
        Dialect::Avr109 => "atmega32u4",
        Dialect::Jtag2Updi => "atmega4809",
    }
}

/// The bytes at the top of the flash that the bootloader of a dialect may occupy. The size
/// cannot be read back: Optiboot (512 bytes) answers at 115200 baud, ATmegaBOOT (2 KiB) at the
/// slower rates; the wiring bootloader of the Mega 2560 takes 8 KiB and Caterina 4 KiB.
///
/// The match is exhaustive: a new dialect must say where its bootloader sits, because a wrong
/// answer lets a write or an erase reach the bootloader.
pub(crate) fn bootloader_size(dialect: Dialect, baud_rate: u32) -> u64 {
    match dialect {
        Dialect::Stk500v1 if baud_rate == 115_200 => 0x200,
        Dialect::Stk500v1 => 0x800,
        Dialect::Stk500v2 => 0x2000,
        Dialect::Avr109 => 0x1000,
        Dialect::Jtag2Updi => 0,
    }
}

/// The end of the flash the bootloader of `dialect` leaves to the application: below the
/// bootloader, and on STK500v2 below the last page the wiring bootloader erases, its `APP_END`,
/// twice its size under the end of flash (16 KiB on the ATmega2560): it programs the pages
/// above without erasing them.
pub(crate) fn writable_to(chip: &Chip, dialect: Dialect, baud_rate: u32) -> u64 {
    let size = bootloader_size(dialect, baud_rate);
    let reserved = match dialect {
        Dialect::Stk500v2 => size.saturating_mul(2),
        Dialect::Stk500v1 | Dialect::Avr109 | Dialect::Jtag2Updi => size,
    };
    chip.flash_size.saturating_sub(reserved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanoflash_layout::manifest::{Protocol, address_limit, erase_unit};

    #[test]
    fn finds_chips_by_signature() {
        let chip = from_signature([0x1E, 0x95, 0x0F]).unwrap();
        assert_eq!(
            (chip.name, chip.flash_size, chip.page_size),
            ("atmega328p", 0x8000, 0x80)
        );
        let chip = from_signature([0x1E, 0x98, 0x01]).unwrap();
        assert_eq!(
            (chip.name, chip.flash_size, chip.page_size),
            ("atmega2560", 0x4_0000, 0x100)
        );
        assert_eq!(
            from_signature([0x1E, 0x95, 0x87]).unwrap().name,
            "atmega32u4"
        );
        assert_eq!(
            from_signature([0x1E, 0x96, 0x51]).unwrap().name,
            "atmega4809"
        );
        assert_eq!(from_signature([0x1E, 0x95, 0x16]), None);
    }

    #[test]
    fn bootloader_sizes() {
        assert_eq!(bootloader_size(Dialect::Stk500v1, 115_200), 0x200);
        assert_eq!(bootloader_size(Dialect::Stk500v1, 57_600), 0x800);
        assert_eq!(bootloader_size(Dialect::Stk500v2, 115_200), 0x2000);
        assert_eq!(bootloader_size(Dialect::Avr109, 57_600), 0x1000);
        assert_eq!(bootloader_size(Dialect::Jtag2Updi, 115_200), 0);
    }

    #[test]
    fn writable_flash_ends_below_the_bootloader() {
        let chip = |name| *CHIPS.iter().find(|chip| chip.name == name).unwrap();
        assert_eq!(
            writable_to(&chip("atmega328p"), Dialect::Stk500v1, 115_200),
            0x7E00
        );
        assert_eq!(
            writable_to(&chip("atmega328p"), Dialect::Stk500v1, 57_600),
            0x7800
        );
        // The wiring bootloader erases nothing from 0x3C000, 16 KiB under the end of flash.
        assert_eq!(
            writable_to(&chip("atmega2560"), Dialect::Stk500v2, 115_200),
            0x3_C000
        );
        assert_eq!(
            writable_to(&chip("atmega32u4"), Dialect::Avr109, 57_600),
            0x7000
        );
    }

    #[test]
    fn bootloaders_leave_whole_pages() {
        // The page loop pads the last page of an image up to `writable_to`, never past it.
        for chip in CHIPS {
            for dialect in [
                Dialect::Stk500v1,
                Dialect::Stk500v2,
                Dialect::Avr109,
                Dialect::Jtag2Updi,
            ] {
                for rate in [57_600, 115_200] {
                    let end = writable_to(&chip, dialect, rate);
                    assert_eq!(end % chip.page_size, 0, "{}", chip.name);
                }
            }
        }
    }

    #[test]
    fn erase_units_cover_every_page() {
        let chip = |name| CHIPS.iter().find(|chip| chip.name == name).unwrap();
        // Images start on a page of the chip each protocol flashes.
        assert_eq!(erase_unit(Protocol::Stk500v1), chip("atmega328p").page_size);
        assert_eq!(erase_unit(Protocol::Stk500v2), chip("atmega2560").page_size);
        assert_eq!(erase_unit(Protocol::Avr109), chip("atmega32u4").page_size);
        assert_eq!(
            erase_unit(Protocol::Jtag2Updi),
            chip("atmega4809").page_size
        );
        assert_eq!(address_limit(Protocol::Stk500v2), 1 << 32);
    }
}
