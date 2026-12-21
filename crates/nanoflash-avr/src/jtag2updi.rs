// The JTAGICE mkII message format and the commands that a JTAG2UPDI bridge takes, from the
// observed behaviour of avrdude (GPL-2.0-or-later, `jtagmkII.c`) and of the jtag2updi firmware
// (ElTangas, with Arduino's MuxTO variant on the Nano Every); behaviour references only (facts,
// values and command sequences), no code is taken from either.

//! The JTAGICE mkII framing of a JTAG2UPDI bridge: the messages, their checksum and the commands
//! that program a MegaAVR-0 chip such as the ATmega4809.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;

use super::excerpt;

/// The first byte of every message.
pub(crate) const START: u8 = 0x1b;
/// The byte after the header fields, before the body.
pub(crate) const TOKEN: u8 = 0x0e;
/// The bytes before the body: start, sequence (2), body length (4) and token.
pub(crate) const HEADER_LENGTH: usize = 8;
/// The CRC-16 after the body.
pub(crate) const CRC_LENGTH: usize = 2;
/// The longest body an answer may have: a longer announced length is noise. The longest real
/// answer is a read of a page, a few hundred bytes at most.
pub(crate) const MAXIMUM_BODY: usize = 700;

/// The memory type of the application flash (`MTYPE_FLASH`).
pub(crate) const MTYPE_FLASH: u8 = 0xc0;
/// The memory type of the signature in programming mode (`MTYPE_SIGN_JTAG`).
pub(crate) const MTYPE_SIGN_JTAG: u8 = 0xb4;

pub(crate) const CMND_SIGN_OFF: u8 = 0x00;
pub(crate) const CMND_SIGN_ON: u8 = 0x01;
pub(crate) const CMND_SET_PARAMETER: u8 = 0x02;
pub(crate) const CMND_WRITE_MEMORY: u8 = 0x04;
pub(crate) const CMND_READ_MEMORY: u8 = 0x05;
pub(crate) const CMND_GO: u8 = 0x08;
pub(crate) const CMND_SET_DEVICE_DESCRIPTOR: u8 = 0x0c;
pub(crate) const CMND_ENTER_PROGMODE: u8 = 0x14;
pub(crate) const CMND_LEAVE_PROGMODE: u8 = 0x15;
pub(crate) const CMND_XMEGA_ERASE: u8 = 0x34;

/// What `CMND_XMEGA_ERASE` erases: the whole chip, or the page at an address.
const XMEGA_ERASE_CHIP: u8 = 0x00;
const XMEGA_ERASE_APP_PAGE: u8 = 0x04;

pub(crate) const RSP_OK: u8 = 0x80;
pub(crate) const RSP_MEMORY: u8 = 0x82;
pub(crate) const RSP_SIGN_ON: u8 = 0x86;
const RSP_ILLEGAL_MCU_STATE: u8 = 0xa5;
const RSP_NO_TARGET_POWER: u8 = 0xab;

/// The parameter of the baud rate of the bridge, and its value for 115200 baud.
const PARAM_BAUD_RATE: u8 = 0x05;
const BAUD_115200: u8 = 0x07;

/// Where the signature is, in the address space of `MTYPE_SIGN_JTAG`.
pub(crate) const SIGNATURE_ADDRESS: u32 = 0x1100;
/// The start of the flash in the data space of the ATmega4809. The firmware takes a 16-bit
/// address for its NVM version 1, so the flash of 48 KiB ends exactly at 0x10000.
pub(crate) const FLASH_ADDRESS: u32 = 0x4000;

/// The CRC-16 of a message: the reflected polynomial 0x8408 (CCITT), starting from 0xFFFF, with
/// no final inversion.
pub(crate) fn crc(bytes: &[u8]) -> u16 {
    let mut crc = 0xffff_u16;
    for &byte in bytes {
        crc ^= u16::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0x8408
            } else {
                crc >> 1
            };
        }
    }
    crc
}

/// The message with this sequence number and `body`; `None` when the body is too long or its
/// buffer cannot be allocated.
pub(crate) fn packet(sequence: u16, body: &[u8]) -> Option<Vec<u8>> {
    let body_length = u32::try_from(body.len()).ok()?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve(body.len().saturating_add(HEADER_LENGTH + CRC_LENGTH))
        .ok()?;
    bytes.push(START);
    bytes.extend_from_slice(&sequence.to_le_bytes());
    bytes.extend_from_slice(&body_length.to_le_bytes());
    bytes.push(TOKEN);
    bytes.extend_from_slice(body);
    let sum = crc(&bytes);
    bytes.extend_from_slice(&sum.to_le_bytes());
    Some(bytes)
}

/// The length of the whole message that starts with `header`: the header, the body and the CRC;
/// `None` when it does not start a message or its body is longer than [`MAXIMUM_BODY`].
pub(crate) fn message_length(header: &[u8]) -> Option<usize> {
    let [START, _, _, first, second, third, fourth, _] = *header else {
        return None;
    };
    let body = usize::try_from(u32::from_le_bytes([first, second, third, fourth])).ok()?;
    if body > MAXIMUM_BODY {
        return None;
    }
    HEADER_LENGTH.checked_add(body)?.checked_add(CRC_LENGTH)
}

/// The body of the answer `bytes` to the command `command`, sent with `sequence`, after the
/// header, the sequence number and the CRC are checked.
pub(crate) fn answer(bytes: &[u8], sequence: u16, command: u8) -> Result<Vec<u8>, String> {
    let [
        start,
        sequence_low,
        sequence_high,
        first,
        second,
        third,
        fourth,
        token,
        rest @ ..,
    ] = bytes
    else {
        return Err(format!("the JTAG2 message is only {} bytes", bytes.len()));
    };
    if *start != START || *token != TOKEN {
        return Err(format!(
            "expected JTAG2 start 1b and token 0e, got {}",
            excerpt(bytes)
        ));
    }
    let received = u16::from_le_bytes([*sequence_low, *sequence_high]);
    if received != sequence {
        return Err(format!(
            "expected JTAG2 sequence {sequence}, got {received}"
        ));
    }
    let announced = u32::from_le_bytes([*first, *second, *third, *fourth]);
    let body_length = usize::try_from(announced)
        .ok()
        .filter(|length| *length <= MAXIMUM_BODY)
        .ok_or_else(|| format!("JTAG2 message says {announced} body bytes"))?;
    let (body, checksum) = rest.split_at_checked(body_length).ok_or_else(|| {
        format!(
            "JTAG2 message says {body_length} body bytes, but has {} bytes",
            bytes.len()
        )
    })?;
    let [low, high] = *checksum else {
        return Err(format!(
            "JTAG2 message says {body_length} body bytes, but has {} bytes",
            bytes.len()
        ));
    };
    let expected = u16::from_le_bytes([low, high]);
    let actual = crc(bytes
        .get(..HEADER_LENGTH.saturating_add(body_length))
        .unwrap_or_default());
    if expected != actual {
        return Err(format!(
            "JTAG2 CRC is 0x{expected:04x}, expected 0x{actual:04x}"
        ));
    }
    if body.is_empty() {
        return Err(format!("JTAG2 command 0x{command:02x} returned no status"));
    }
    Ok(body.to_vec())
}

/// The name of a status code that a bridge answers with.
fn response_name(code: u8) -> Option<&'static str> {
    Some(match code {
        RSP_OK => "RSP_OK",
        0x81 => "RSP_PARAMETER",
        RSP_MEMORY => "RSP_MEMORY",
        RSP_SIGN_ON => "RSP_SIGN_ON",
        0xa0 => "RSP_FAILED",
        0xa1 => "RSP_ILLEGAL_PARAMETER",
        0xa2 => "RSP_ILLEGAL_MEMORY_TYPE",
        0xa3 => "RSP_ILLEGAL_MEMORY_RANGE",
        RSP_ILLEGAL_MCU_STATE => "RSP_ILLEGAL_MCU_STATE",
        0xa6 => "RSP_ILLEGAL_VALUE",
        0xa9 => "RSP_ILLEGAL_JTAG_ID",
        0xaa => "RSP_ILLEGAL_COMMAND",
        RSP_NO_TARGET_POWER => "RSP_NO_TARGET_POWER",
        _ => return None,
    })
}

fn describe(code: u8) -> String {
    match response_name(code) {
        Some(name) => format!("{name} (0x{code:02x})"),
        None => format!("0x{code:02x}"),
    }
}

/// Why `body` is not the answer `expected` to `command`: both status codes by name, the
/// parameters that follow the status, and what the firmware means by it, when it says.
pub(crate) fn unexpected(command: u8, expected: u8, body: &[u8]) -> String {
    let Some((&code, parameters)) = body.split_first() else {
        return format!("expected {}, got no status", describe(expected));
    };
    let mut text = format!("expected {}, got {}", describe(expected), describe(code));
    if !parameters.is_empty() {
        let _ = write!(text, " with {}", excerpt(parameters));
    }
    // The firmware reports the lock bit of the chip in bit 0 of the parameter of a refused
    // `CMND_ENTER_PROGMODE`; for the other commands the same bit only says that the chip is not
    // in programming mode.
    match (command, code, parameters.first()) {
        (CMND_ENTER_PROGMODE, RSP_ILLEGAL_MCU_STATE, Some(state)) if state & 1 != 0 => {
            text.push_str(": the chip is locked, and UPDI does not allow programming it");
        }
        (_, RSP_ILLEGAL_MCU_STATE, _) => {
            text.push_str(": the chip is not in programming mode");
        }
        (_, RSP_NO_TARGET_POWER, _) => {
            text.push_str(": the bridge does not reach the chip over UPDI: check the board");
        }
        _ => {}
    }
    text
}

/// `CMND_SET_PARAMETER` for the baud rate of 115200.
pub(crate) fn set_parameter_baud() -> [u8; 3] {
    [CMND_SET_PARAMETER, PARAM_BAUD_RATE, BAUD_115200]
}

/// `CMND_SET_DEVICE_DESCRIPTOR`: the firmware reads only the flash page size (16 bits at byte
/// 244, here 128 bytes) and the EEPROM page size (byte 246, here 64 bytes) of the ATmega4809, and
/// the rest of the 247 bytes is zero.
pub(crate) fn set_device_descriptor() -> [u8; 247] {
    let mut body = [0_u8; 247];
    body[0] = CMND_SET_DEVICE_DESCRIPTOR;
    body[244] = 128;
    body[246] = 64;
    body
}

/// `CMND_READ_MEMORY` of `length` bytes of `memory` at `address`.
pub(crate) fn read_memory(memory: u8, address: u32, length: u16) -> [u8; 9] {
    let [length_low, length_high] = length.to_le_bytes();
    let [low, middle, high, _] = address.to_le_bytes();
    [
        CMND_READ_MEMORY,
        memory,
        length_low,
        length_high,
        0,
        0,
        low,
        middle,
        high,
    ]
}

/// `CMND_WRITE_MEMORY` of `data` to the flash at `address`; `None` when the data is longer than
/// 65535 bytes or its buffer cannot be allocated.
pub(crate) fn write_memory(address: u32, data: &[u8]) -> Option<Vec<u8>> {
    let [length_low, length_high] = u16::try_from(data.len()).ok()?.to_le_bytes();
    let [low, middle, high, _] = address.to_le_bytes();
    let mut body = Vec::new();
    body.try_reserve(data.len().saturating_add(10)).ok()?;
    body.extend_from_slice(&[
        CMND_WRITE_MEMORY,
        MTYPE_FLASH,
        length_low,
        length_high,
        0,
        0,
        low,
        middle,
        high,
        0,
    ]);
    body.extend_from_slice(data);
    Some(body)
}

/// `CMND_XMEGA_ERASE` of the flash page at `address`.
pub(crate) fn erase_page(address: u32) -> [u8; 5] {
    let [low, middle, high, _] = address.to_le_bytes();
    [CMND_XMEGA_ERASE, XMEGA_ERASE_APP_PAGE, low, middle, high]
}

/// `CMND_XMEGA_ERASE` of the whole chip: the flash and, unless the EESAVE fuse is set, the
/// EEPROM.
pub(crate) fn erase_chip() -> [u8; 2] {
    [CMND_XMEGA_ERASE, XMEGA_ERASE_CHIP]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jtag2_packet() {
        let bytes = packet(1, &[CMND_SIGN_ON]).unwrap();
        assert_eq!(bytes[..8], [0x1b, 1, 0, 1, 0, 0, 0, 0x0e]);
        assert_eq!(bytes[8], CMND_SIGN_ON);
        assert_eq!(bytes.len(), 11);
        // The CRC of the sign-on message, as the bridge computes it.
        assert_eq!(bytes[9..], [0x4c, 0x16]);
        assert_eq!(message_length(&bytes[..8]), Some(11));
    }

    #[test]
    fn jtag2_addresses_and_descriptor() {
        assert_eq!(
            read_memory(MTYPE_SIGN_JTAG, SIGNATURE_ADDRESS, 3)[6..],
            [0, 0x11, 0]
        );
        assert_eq!(&erase_page(FLASH_ADDRESS + 128)[1..], &[4, 0x80, 0x40, 0]);
        assert_eq!(erase_chip(), [CMND_XMEGA_ERASE, 0]);
        let descriptor = set_device_descriptor();
        assert_eq!(descriptor[244..], [128, 0, 64]);
        let body = write_memory(0xBF80, &[1, 2]).unwrap();
        assert_eq!(body, [4, 0xc0, 2, 0, 0, 0, 0x80, 0xbf, 0, 0, 1, 2]);
    }

    #[test]
    fn an_answer_is_checked_before_its_body_is_given() {
        let good = packet(7, &[RSP_OK]).unwrap();
        assert_eq!(answer(&good, 7, CMND_GO).unwrap(), [RSP_OK]);
        assert!(
            answer(&good, 8, CMND_GO)
                .unwrap_err()
                .contains("sequence 8")
        );
        assert!(
            answer(&good[..5], 7, CMND_GO)
                .unwrap_err()
                .contains("only 5")
        );
        assert!(
            answer(&good[..10], 7, CMND_GO)
                .unwrap_err()
                .contains("but has 10")
        );
        let mut bad_crc = good.clone();
        *bad_crc.last_mut().unwrap() ^= 1;
        assert!(answer(&bad_crc, 7, CMND_GO).unwrap_err().contains("CRC"));
        let mut bad_token = good.clone();
        bad_token[7] = 0;
        assert!(
            answer(&bad_token, 7, CMND_GO)
                .unwrap_err()
                .contains("token")
        );
        let empty = packet(7, &[]).unwrap();
        assert!(
            answer(&empty, 7, CMND_GO)
                .unwrap_err()
                .contains("no status")
        );
        let mut long = packet(7, &[RSP_OK]).unwrap();
        long[3..7].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(
            answer(&long, 7, CMND_GO)
                .unwrap_err()
                .contains("body bytes")
        );
        assert_eq!(message_length(&long[..8]), None);
    }

    #[test]
    fn a_refusal_is_named() {
        assert_eq!(
            unexpected(CMND_ENTER_PROGMODE, RSP_OK, &[0xa5, 0x83]),
            "expected RSP_OK (0x80), got RSP_ILLEGAL_MCU_STATE (0xa5) with 83: the chip is locked, \
             and UPDI does not allow programming it"
        );
        assert!(
            unexpected(CMND_READ_MEMORY, RSP_MEMORY, &[0xa5, 0x01])
                .ends_with("the chip is not in programming mode")
        );
        assert!(unexpected(CMND_ENTER_PROGMODE, RSP_OK, &[0xab]).contains("reach the chip"));
        assert_eq!(
            unexpected(CMND_GO, RSP_OK, &[0x42]),
            "expected RSP_OK (0x80), got 0x42"
        );
        assert_eq!(
            unexpected(CMND_GO, RSP_OK, &[]),
            "expected RSP_OK (0x80), got no status"
        );
    }
}
