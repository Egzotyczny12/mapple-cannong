//! Pure decoder for the cannong FocalTech FTS8719-family touch report.
//!
//! The caller owns SPI setup, transport integrity checks, locking, and input
//! event delivery. This module only validates and decodes a completed report.

const MAX_TOUCHES: usize = 10;
const POINT_BYTES: usize = 6;
const HEADER_BYTES: usize = 3;
const REPORT_BYTES: usize = HEADER_BYTES + MAX_TOUCHES * POINT_BYTES;
const REPORT_STATUS: u8 = 0x90;
const NO_POINT_ID: u8 = 0x0a;

const ERR_ARGUMENT: i32 = -1;
const ERR_LENGTH: i32 = -2;
const ERR_STATUS: i32 = -3;
const ERR_RECOVERY: i32 = -4;
const ERR_POINT_COUNT: i32 = -5;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Fts8719Contact {
    pub id: u8,
    /// Raw FocalTech event field: 0 down, 1 up, 2 contact, 3 reserved.
    pub phase: u8,
    pub x: u16,
    pub y: u16,
    pub pressure: u8,
    pub area: u8,
}

const EMPTY_CONTACT: Fts8719Contact = Fts8719Contact {
    id: 0,
    phase: 0,
    x: 0,
    y: 0,
    pressure: 0,
    area: 0,
};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Fts8719Frame {
    /// Active point count from report byte 2, low nibble.
    pub reported_points: u8,
    /// Number of point records present before the first unused ID.
    pub event_count: u8,
    pub contacts: [Fts8719Contact; MAX_TOUCHES],
}

impl Fts8719Frame {
    const fn empty() -> Self {
        Self {
            reported_points: 0,
            event_count: 0,
            contacts: [EMPTY_CONTACT; MAX_TOUCHES],
        }
    }
}

/// Decode one complete FTS8719-family report into a C-compatible frame.
///
/// The function performs no SPI access and writes no device state. FocalTech's
/// configured 10-point format has a 3-byte header and ten 6-byte records.
/// Return 0 on success; negative values match the error constants in
/// `include/cannong_fts8719.h`.
///
/// # Safety
/// `report` must reference `report_len` readable bytes. `output` must reference
/// one writable, correctly aligned `Fts8719Frame`. The two regions may overlap.
#[no_mangle]
pub unsafe extern "C" fn cannong_fts8719_parse(
    report: *const u8,
    report_len: usize,
    output: *mut Fts8719Frame,
) -> i32 {
    if report.is_null() || output.is_null() {
        return ERR_ARGUMENT;
    }
    if report_len < REPORT_BYTES {
        return ERR_LENGTH;
    }

    let bytes = unsafe { core::slice::from_raw_parts(report, REPORT_BYTES) };

    if bytes[2] == 0xef && bytes[3] == 0xef && bytes[4] == 0xef {
        return ERR_RECOVERY;
    }
    if bytes[1] & 0xf0 != REPORT_STATUS {
        return ERR_STATUS;
    }

    let reported_points = bytes[2] & 0x0f;
    if reported_points as usize > MAX_TOUCHES {
        return ERR_POINT_COUNT;
    }

    let mut decoded = Fts8719Frame::empty();
    decoded.reported_points = reported_points;

    let mut slot = 0;
    while slot < MAX_TOUCHES {
        let base = HEADER_BYTES + slot * POINT_BYTES;
        let id = bytes[base + 2] >> 4;
        if id >= NO_POINT_ID {
            break;
        }

        let x_high = (bytes[base] & 0x0f) as u16;
        let x_low = bytes[base + 1] as u16;
        let y_high = (bytes[base + 2] & 0x0f) as u16;
        let y_low = bytes[base + 3] as u16;
        decoded.contacts[slot] = Fts8719Contact {
            id,
            phase: bytes[base] >> 6,
            x: (x_high << 8) | x_low,
            y: (y_high << 8) | y_low,
            pressure: bytes[base + 4],
            area: bytes[base + 5] >> 4,
        };
        decoded.event_count += 1;
        slot += 1;
    }

    unsafe { output.write(decoded) };
    0
}
