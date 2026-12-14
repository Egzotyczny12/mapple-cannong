#![cfg_attr(not(test), no_std)]
//! MT6853 peripheral-mode diagnostics. The caller supplies a mapped, clocked
//! bus reader. Offsets are relative to IPPC and the device MAC respectively.
//! No address mapping, power sequencing, writes or polling here.
use core::sync::atomic::{AtomicI32, Ordering};
static LAST: AtomicI32 = AtomicI32::new(-5);

/// A panic must never poll USB. -5 means no reader has sampled the hardware.
#[no_mangle]
pub extern "C" fn cannong_mtu3_last() -> i32 {
    LAST.load(Ordering::Relaxed)
}

type Read = extern "C" fn(bank: u32, offset: u32) -> i64;
const IPPC: u32 = 0;
const MAC: u32 = 1;
const READY: u32 = (1 << 10) | (1 << 8) | 1;

/// Return raw SSUSB_DEV_SPEED (0..7), or a negative diagnostic.
/// -1 = no reader, -2 = read failed, -3 = clocks/reset, -4 = no VBUS.
#[no_mangle]
pub extern "C" fn cannong_mtu3_snapshot(reader: Option<Read>) -> i32 {
    let Some(read) = reader else { return -1 };
    let result = sample(|bank, offset| u32::try_from(read(bank, offset)).ok());
    LAST.store(result, Ordering::Relaxed);
    result
}
fn sample(mut read: impl FnMut(u32, u32) -> Option<u32>) -> i32 {
    let Some(status) = read(IPPC, 0x10) else {
        return -2;
    };
    if status & (READY | (1 << 30)) != READY {
        return -3;
    }
    let Some(usb2) = read(IPPC, 0x14) else {
        return -2;
    };
    if usb2 & 1 == 0 {
        return -3;
    }
    let Some(otg) = read(IPPC, 0x18) else {
        return -2;
    };
    if otg & (1 << 9) == 0 {
        return -4;
    }
    read(MAC, 0x800).map_or(-2, |v| (v & 7) as i32)
}

#[test]
fn gate_mac_reads() {
    assert_eq!(cannong_mtu3_snapshot(None), -1);
    for (values, result) in [
        (vec![0], -3),
        (vec![READY | (1 << 30)], -3),
        (vec![READY, 0], -3),
        (vec![READY, 1, 0], -4),
        (vec![READY, 1, 512, 0x103], 3),
    ] {
        let mut sequence = [(IPPC, 16), (IPPC, 20), (IPPC, 24), (MAC, 2048)]
            .into_iter()
            .zip(values);
        assert_eq!(
            sample(|b, o| {
                let (expected, value) = sequence.next().unwrap();
                assert_eq!(expected, (b, o));
                Some(value)
            }),
            result
        );
        assert!(sequence.next().is_none());
    }
    assert_eq!(sample(|_, _| None), -2);
}

#[test]
fn panic_status_is_cached() {
    extern "C" fn failed(_: u32, _: u32) -> i64 {
        -1
    }
    assert_eq!(cannong_mtu3_last(), -5);
    assert_eq!(cannong_mtu3_snapshot(Some(failed)), -2);
    assert_eq!(cannong_mtu3_snapshot(None), -1);
    assert_eq!(cannong_mtu3_last(), -2);
}
