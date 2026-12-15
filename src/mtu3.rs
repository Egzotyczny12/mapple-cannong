#![cfg_attr(not(test), no_std)]
//! MT6853 peripheral-mode diagnostics. The caller supplies a mapped, clocked
//! bus reader. Offsets are relative to IPPC and the device MAC respectively.
//! No address mapping, power sequencing, writes or polling here.
use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};

#[path = "usb.rs"]
pub mod usb;
#[path = "fts8719.rs"]
pub mod fts8719;

static LAST: AtomicI32 = AtomicI32::new(-5);

const QMU_GPD_BYTES: usize = 16;
const QMU_GPD_IOC: u8 = 1 << 7;
const QMU_GPD_HWO: u8 = 1;
const QMU_GPD_TX_ZLP: u8 = 1 << 5;
const QMU_DMA_LIMIT: u64 = 1 << 36;
const DMA_ARENA_ALIGN: usize = 16 * 1024;
const DMA_ARENA_BYTES: usize = 64 * 1024;
const DMA_CHECK_GRANULE: usize = 4 * 1024;
const DMA_CACHE_LINE_BYTES: usize = 64; // MT6853 XNU MMU_CLINE is 6.
const DMA_SYNC_CLEAN: u32 = 0;
const DMA_SYNC_FLUSH: u32 = 1;
// Mach-O's final __bss section is only guaranteed 4 KiB alignment by the
// current linker, so reserve enough extra space to align the usable window.
const DMA_ARENA_STORAGE_BYTES: usize =
    DMA_ARENA_BYTES + DMA_ARENA_ALIGN - DMA_CHECK_GRANULE;

#[repr(C, align(4096))]
struct Mtu3DmaArena([u8; DMA_ARENA_STORAGE_BYTES]);

// Kernel-image BSS is already owned by XNU before IOKit or the VM allocator is
// available. arm_init verifies every page's translation before publishing PA.
static mut DMA_ARENA: Mtu3DmaArena = Mtu3DmaArena([0; DMA_ARENA_STORAGE_BYTES]);
static DMA_ARENA_PA: AtomicU64 = AtomicU64::new(0);

unsafe fn dma_arena_ptr() -> Option<*mut u8> {
    let base = unsafe { core::ptr::addr_of_mut!(DMA_ARENA.0).cast::<u8>() };
    let base_addr = base.addr();
    if base_addr & (DMA_CHECK_GRANULE - 1) != 0 {
        return None;
    }
    let offset = (DMA_ARENA_ALIGN - base_addr % DMA_ARENA_ALIGN) % DMA_ARENA_ALIGN;
    if offset + DMA_ARENA_BYTES > DMA_ARENA_STORAGE_BYTES {
        return None;
    }
    Some(unsafe { base.add(offset) })
}

/// Verify and reserve the kernel-image DMA arena without touching MTU3.
/// `translate` must be XNU's ml_vtophys after pmap_bootstrap has completed.
/// Returns 0 on success; -1 for no translator; -2 for invalid alignment or
/// translation; -3 for an address outside the controller's 36-bit range; -4
/// if the arena is not physically contiguous.
#[no_mangle]
pub extern "C" fn cannong_mtu3_dma_reserve(
    translate: Option<extern "C" fn(usize) -> u64>,
) -> i32 {
    let Some(translate) = translate else { return -1 };
    if DMA_ARENA_PA.load(Ordering::Acquire) != 0 {
        return 0;
    }

    let Some(arena) = (unsafe { dma_arena_ptr() }) else { return -2 };
    let va = arena.addr();
    if va & (DMA_ARENA_ALIGN - 1) != 0 {
        return -2;
    }
    let pa = translate(va);
    if pa == 0 {
        return -2;
    }
    if pa & (DMA_ARENA_ALIGN as u64 - 1) != 0
        || pa >= QMU_DMA_LIMIT
        || pa + DMA_ARENA_BYTES as u64 > QMU_DMA_LIMIT
    {
        return -3;
    }

    let mut offset = DMA_CHECK_GRANULE;
    while offset < DMA_ARENA_BYTES {
        if translate(va + offset) != pa + offset as u64 {
            return -4;
        }
        offset += DMA_CHECK_GRANULE;
    }

    // The loader has already zero-filled the kernel-image BSS; publish only
    // after translation and range validation have completed.
    DMA_ARENA_PA.store(pa, Ordering::Release);
    0
}

/// Return the verified arena to a later MTU3 backend.
///
/// # Safety
/// Each output pointer must be writable and correctly aligned for its type.
#[no_mangle]
pub unsafe extern "C" fn cannong_mtu3_dma_get(
    out_va: *mut *mut u8,
    out_pa: *mut u64,
    out_len: *mut usize,
) -> i32 {
    if out_va.is_null() || out_pa.is_null() || out_len.is_null() {
        return -1;
    }
    let pa = DMA_ARENA_PA.load(Ordering::Acquire);
    if pa == 0 {
        return -2;
    }
    let Some(arena) = (unsafe { dma_arena_ptr() }) else { return -2 };
    unsafe {
        out_va.write(arena);
        out_pa.write(pa);
        out_len.write(DMA_ARENA_BYTES);
    }
    0
}

type CacheSync = extern "C" fn(address: usize, length: usize);

/// Synchronize a cache-line-aligned range in the verified DMA arena.
///
/// `operation` 0 cleans CPU writes to the point of coherency before device
/// reads. Operation 1 cleans and invalidates before device writes or after the
/// device has completed, before CPU reads. The supplied functions must provide
/// the matching XNU cache operation and a completion barrier.
///
/// Returns 0 on success; -1 before arena reservation; -2 for an invalid or
/// out-of-range span; -3 for an unsupported operation; -4 if its callback is
/// missing; -5 if the linked arena storage does not meet its alignment rule.
#[no_mangle]
pub extern "C" fn cannong_mtu3_dma_sync(
    offset: usize,
    length: usize,
    operation: u32,
    clean: Option<CacheSync>,
    flush: Option<CacheSync>,
) -> i32 {
    if DMA_ARENA_PA.load(Ordering::Acquire) == 0 {
        return -1;
    }
    let Some(end) = offset.checked_add(length) else {
        return -2;
    };
    if length == 0
        || offset & (DMA_CACHE_LINE_BYTES - 1) != 0
        || length & (DMA_CACHE_LINE_BYTES - 1) != 0
        || end > DMA_ARENA_BYTES
    {
        return -2;
    }
    let sync = match operation {
        DMA_SYNC_CLEAN => clean,
        DMA_SYNC_FLUSH => flush,
        _ => return -3,
    };
    let Some(sync) = sync else { return -4 };
    let Some(base) = (unsafe { dma_arena_ptr() }) else { return -5 };
    let address = unsafe { base.add(offset) }.addr();
    core::sync::atomic::compiler_fence(Ordering::SeqCst);
    sync(address, length);
    core::sync::atomic::compiler_fence(Ordering::SeqCst);
    0
}

/// Build one MediaTek QMU general-purpose descriptor for the MT6853's 36-bit
/// device controller. This only formats memory; it never maps DMA memory,
/// synchronizes caches, touches MMIO, or starts a queue.
///
/// `direction` is 0 for TX and 1 for RX. `zero_packet` is 0 or 1 and is only
/// valid for TX. The output has HWO clear and a checksum computed as if HWO
/// were set. The caller must sync the descriptor body, call
/// `cannong_mtu3_dma_sync` over the full cache line, call
/// `cannong_mtu3_qmu_publish_gpd`, sync that cache line again, then make the
/// queue visible to QMU. Cache lines contain four GPDs; the caller must keep
/// each line exclusively CPU-owned or QMU-owned at any one time.
///
/// Returns 0 on success; -1 for a null or unaligned output pointer; -2 for an
/// invalid direction/flag combination; -3 for an out-of-range or unaligned
/// next-descriptor address; -4 for an invalid data address or length.
///
/// # Safety
/// `out` must point to a writable 16-byte descriptor slot, aligned to 16 bytes.
/// The caller must keep this slot unavailable to QMU until it has synchronized
/// the descriptor body and explicitly published HWO.
#[no_mangle]
pub unsafe extern "C" fn cannong_mtu3_qmu_prepare_gpd(
    out: *mut u8,
    next_pa: u64,
    buffer_pa: u64,
    length: u32,
    direction: u32,
    zero_packet: u32,
) -> i32 {
    if out.is_null() || out.addr() & (QMU_GPD_BYTES - 1) != 0 {
        return -1;
    }
    if direction > 1 || zero_packet > 1 || (direction == 1 && zero_packet != 0) {
        return -2;
    }
    if next_pa == 0 || next_pa >= QMU_DMA_LIMIT || next_pa & (QMU_GPD_BYTES as u64 - 1) != 0 {
        return -3;
    }
    if buffer_pa >= QMU_DMA_LIMIT
        || length > u16::MAX as u32
        || (direction == 1 && length == 0)
        || (length != 0 && buffer_pa == 0)
    {
        return -4;
    }
    if buffer_pa + length as u64 > QMU_DMA_LIMIT {
        return -4;
    }

    let mut bytes = [0u8; QMU_GPD_BYTES];
    bytes[0] = QMU_GPD_IOC;
    bytes[4..8].copy_from_slice(&(next_pa as u32).to_le_bytes());
    bytes[8..12].copy_from_slice(&(buffer_pa as u32).to_le_bytes());

    if direction == 0 {
        // TX stores the next and buffer address high nibbles in data_buf_len.
        let high = (((next_pa >> 32) as u16 & 0x0f) << 4)
            | ((buffer_pa >> 32) as u16 & 0x0f);
        bytes[2..4].copy_from_slice(&high.to_le_bytes());
        bytes[12..14].copy_from_slice(&(length as u16).to_le_bytes());
        if zero_packet != 0 {
            bytes[15] = QMU_GPD_TX_ZLP;
        }
    } else {
        // RX stores capacity in data_buf_len and address high nibbles in ext_len.
        bytes[2..4].copy_from_slice(&(length as u16).to_le_bytes());
        bytes[14] = (((next_pa >> 32) as u8 & 0x0f) << 4)
            | ((buffer_pa >> 32) as u8 & 0x0f);
    }

    // QMU validates the checksum as though HWO were already set.
    let sum = bytes.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    bytes[1] = 0xffu8.wrapping_sub(sum.wrapping_add(QMU_GPD_HWO));
    unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), out, QMU_GPD_BYTES) };
    core::sync::atomic::compiler_fence(Ordering::Release);
    0
}

/// Publish a previously prepared descriptor to QMU by setting its HWO bit.
/// The caller must have synchronized all other descriptor bytes first, and
/// must synchronize the ownership byte before queue start/resume. This helper
/// does not perform cache maintenance or ring management.
///
/// Returns 0 on success; -1 for a null or unaligned pointer; -2 if HWO is
/// already set.
///
/// # Safety
/// `out` must point to a writable, 16-byte-aligned QMU descriptor. No device
/// may concurrently own the descriptor before this call.
#[no_mangle]
pub unsafe extern "C" fn cannong_mtu3_qmu_publish_gpd(out: *mut u8) -> i32 {
    if out.is_null() || out.addr() & (QMU_GPD_BYTES - 1) != 0 {
        return -1;
    }
    let flag = unsafe { out.read_volatile() };
    if flag & QMU_GPD_HWO != 0 {
        return -2;
    }

    #[cfg(target_arch = "aarch64")]
    unsafe {
        core::arch::asm!("dmb oshst", options(nostack, preserves_flags));
    }
    #[cfg(not(target_arch = "aarch64"))]
    core::sync::atomic::compiler_fence(Ordering::Release);

    unsafe { out.write_volatile(flag | QMU_GPD_HWO) };
    #[cfg(target_arch = "aarch64")]
    unsafe {
        core::arch::asm!("dmb sy", options(nostack, preserves_flags));
    }
    #[cfg(not(target_arch = "aarch64"))]
    core::sync::atomic::compiler_fence(Ordering::Release);
    0
}

/// A panic must never poll USB. -5 means no reader has sampled the hardware.
#[no_mangle]
pub extern "C" fn cannong_mtu3_last() -> i32 {
    LAST.load(Ordering::Relaxed)
}

type Read = extern "C" fn(bank: u32, offset: u32) -> i64;
const IPPC: u32 = 0;
const MAC: u32 = 1;
const READY: u32 = (1 << 10) | (1 << 8) | 1;

const SNAP_INFRA_CLOCK: u32 = 1 << 0;
const SNAP_INFRA_DMA: u32 = 1 << 1;
const SNAP_PLL_POWER: u32 = 1 << 2;
const SNAP_IPPC_STATUS: u32 = 1 << 3;
const SNAP_IPPC_USB2_STATUS: u32 = 1 << 4;
const SNAP_IPPC_POWER: u32 = 1 << 5;
const SNAP_IPPC_USB2_PORT: u32 = 1 << 6;
const SNAP_IPPC_OTG_STATUS: u32 = 1 << 7;
const SNAP_MAC_DEVICE_SPEED: u32 = 1 << 8;

/// Whitelisted MT6853 register values from one read-only controller sample.
/// `valid` indicates which registers were reached before a gate failed.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Mtu3Snapshot {
    pub valid: u32,
    pub status: i32,
    pub infra_clock_gate: u32,
    pub infra_dma_gate: u32,
    pub pll_power: u32,
    pub ippc_status: u32,
    pub ippc_usb2_status: u32,
    pub ippc_power: u32,
    pub ippc_usb2_port: u32,
    pub ippc_otg_status: u32,
    pub mac_device_speed: u32,
}

/// Return raw SSUSB_DEV_SPEED (0..7), or a negative diagnostic.
/// -1 = no reader, -2 = read failed, -3 = clocks/reset, -4 = no VBUS.
#[no_mangle]
pub extern "C" fn cannong_mtu3_snapshot(reader: Option<Read>) -> i32 {
    let Some(read) = reader else { return -1 };
    let result = sample(|bank, offset| u32::try_from(read(bank, offset)).ok());
    LAST.store(result, Ordering::Relaxed);
    result
}
// MT6853 maps MAC and IPPC in a single 16 KiB XNU page shared with xHCI.
const PAGE: usize = 0x4000;
const USB_PA: u64 = 0x11200000;

const INFRA_PAGE: u64 = 0x10000000;
const PLL_PAGE: u64 = 0x1000c000;

#[repr(C)]
pub struct Mapping {
    page: *const u8,
    physical: u64,
    length: usize,
}

impl Mapping {
    fn matches(&self, expected: u64) -> bool {
        self.physical == expected
            && self.length == PAGE
            && !self.page.is_null()
            && self.page.addr() & (PAGE - 1) == 0
    }
}

/// Read the three MT6853 device mappings in order. -6 means bad geometry,
/// -8 gated USB/XHCI, -9 gated DMA, -10 PLL off or isolated.
///
/// # Safety
/// Caller must own distinct live, uncached mappings with stable power and PHY
/// throughout. Gate checks cannot establish access rights or enable clocks.
#[no_mangle]
pub unsafe extern "C" fn cannong_mtu3_mapped(infra: Mapping, pll: Mapping, usb: Mapping) -> i32 {
    let mut snapshot = Mtu3Snapshot::default();
    unsafe { cannong_mtu3_mapped_snapshot(infra, pll, usb, &mut snapshot) }
}

/// Collect a gated, read-only snapshot of the MT6853 clocks and USB2 device
/// state. Invalid output pointers return -12; no controller register is
/// written. The caller must provide exclusive, stable, uncached mappings.
///
/// # Safety
/// `output` must be writable and non-overlapping with the mapped device pages.
/// The mappings must meet the same ownership and lifetime requirements as
/// `cannong_mtu3_mapped`.
#[no_mangle]
pub unsafe extern "C" fn cannong_mtu3_mapped_snapshot(
    infra: Mapping,
    pll: Mapping,
    usb: Mapping,
    output: *mut Mtu3Snapshot,
) -> i32 {
    if output.is_null() {
        return -12;
    }
    let mut snapshot = Mtu3Snapshot::default();
    if !infra.matches(INFRA_PAGE)
        || !pll.matches(PLL_PAGE)
        || !usb.matches(USB_PA)
        || infra.page == pll.page
        || infra.page == usb.page
        || pll.page == usb.page
    {
        snapshot.status = -6;
    } else {
        let status = unsafe { check_clocked(infra.page, pll.page, usb.page, &mut snapshot) };
        snapshot.status = status;
    }
    LAST.store(snapshot.status, Ordering::Relaxed);
    unsafe { output.write(snapshot) };
    snapshot.status
}

unsafe fn check_clocked(
    infra: *const u8,
    pll: *const u8,
    page: *const u8,
    snapshot: &mut Mtu3Snapshot,
) -> i32 {
    // INFRACFG_AO starts 0x1000 into its XNU page. Gate status is active-low.
    snapshot.infra_clock_gate = unsafe { infra.add(0x10ac).cast::<u32>().read_volatile() };
    snapshot.valid |= SNAP_INFRA_CLOCK;
    if snapshot.infra_clock_gate & ((1 << 31) | 2) != 0 {
        return -8;
    }
    snapshot.infra_dma_gate = unsafe { infra.add(0x10d8).cast::<u32>().read_volatile() };
    snapshot.valid |= SNAP_INFRA_DMA;
    if snapshot.infra_dma_gate & (1 << 31) != 0 {
        return -9;
    }
    // USBPLL power on, isolation clear, enable set. This does not prove lock.
    snapshot.pll_power = unsafe { pll.add(0x3cc).cast::<u32>().read_volatile() };
    snapshot.valid |= SNAP_PLL_POWER;
    if snapshot.pll_power & 7 != 5 {
        return -10;
    }
    sample(|bank, offset| {
        let index = match (bank, offset) {
            (IPPC, 0x08 | 0x10 | 0x14 | 0x18 | 0x50) => 0x3e00 + offset,
            (MAC, 0x800) => 0x1800,
            _ => return None,
        };
        // Whitelisted offsets are word aligned and inside the single page.
        let value = unsafe { page.add(index as usize).cast::<u32>().read_volatile() };
        match (bank, offset) {
            (IPPC, 0x08) => {
                snapshot.ippc_power = value;
                snapshot.valid |= SNAP_IPPC_POWER;
            }
            (IPPC, 0x10) => {
                snapshot.ippc_status = value;
                snapshot.valid |= SNAP_IPPC_STATUS;
            }
            (IPPC, 0x14) => {
                snapshot.ippc_usb2_status = value;
                snapshot.valid |= SNAP_IPPC_USB2_STATUS;
            }
            (IPPC, 0x18) => {
                snapshot.ippc_otg_status = value;
                snapshot.valid |= SNAP_IPPC_OTG_STATUS;
            }
            (IPPC, 0x50) => {
                snapshot.ippc_usb2_port = value;
                snapshot.valid |= SNAP_IPPC_USB2_PORT;
            }
            (MAC, 0x800) => {
                snapshot.mac_device_speed = value;
                snapshot.valid |= SNAP_MAC_DEVICE_SPEED;
            }
            _ => {}
        }
        Some(value)
    })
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
    let Some(power) = read(IPPC, 0x08) else {
        return -2;
    };
    if power & 1 != 0 {
        return -3;
    }
    let Some(port) = read(IPPC, 0x50) else {
        return -2;
    };
    if port & 7 != 0 {
        return -7;
    } // USB2 host, powered down or disabled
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
        (vec![READY, 1, 1], -3),
        (vec![READY, 1, 0, 1], -7),
        (vec![READY, 1, 0, 2], -7),
        (vec![READY, 1, 0, 4], -7),
        (vec![READY, 1, 0, 0, 0], -4),
        (vec![READY, 1, 0, 0, 512, 0x103], 3),
    ] {
        let mut sequence = [
            (IPPC, 16),
            (IPPC, 20),
            (IPPC, 8),
            (IPPC, 80),
            (IPPC, 24),
            (MAC, 2048),
        ]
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

    #[repr(align(16384))]
    struct Mock([u32; PAGE / 4]);
    let mut regs = Mock([0; PAGE / 4]);
    regs.0[0x3e10 / 4] = READY;
    regs.0[0x3e14 / 4] = 1;
    regs.0[0x3e18 / 4] = 512;
    regs.0[0x1800 / 4] = 0x103;
    let original = regs.0;
    let mut infra = Mock([0; PAGE / 4]);
    let mut pll = Mock([0; PAGE / 4]);
    let map = |m: &Mock, physical| Mapping {
        page: m.0.as_ptr().cast(),
        physical,
        length: PAGE,
    };
    let read = |i: &Mock, p: &Mock| unsafe {
        cannong_mtu3_mapped(map(i, INFRA_PAGE), map(p, PLL_PAGE), map(&regs, USB_PA))
    };
    unsafe {
        let run = |u| cannong_mtu3_mapped(map(&infra, INFRA_PAGE), map(&pll, PLL_PAGE), u);
        assert_eq!(run(map(&regs, USB_PA + 4)), -6);
        assert_eq!(run(map(&infra, USB_PA)), -6);
        assert_eq!(
            run(Mapping {
                length: PAGE - 1,
                ..map(&regs, USB_PA)
            }),
            -6
        );
        assert_eq!(
            run(Mapping {
                page: regs.0.as_ptr().add(1).cast(),
                ..map(&regs, USB_PA)
            }),
            -6
        );
    }
    for mask in [2, 1 << 31] {
        infra.0[0x10ac / 4] = mask;
        assert_eq!(read(&infra, &pll), -8);
    }
    infra.0[0x10ac / 4] = 0;
    infra.0[0x10d8 / 4] = 1 << 31;
    assert_eq!(read(&infra, &pll), -9);
    infra.0[0x10d8 / 4] = 0;
    for bits in [0, 1, 4, 7] {
        pll.0[0x3cc / 4] = bits;
        assert_eq!(read(&infra, &pll), -10);
        assert_eq!(cannong_mtu3_last(), -10);
    }
    pll.0[0x3cc / 4] = 5;
    assert_eq!(read(&infra, &pll), 3);
    assert_eq!(cannong_mtu3_last(), 3);
    assert_eq!(original, regs.0);
}

fn map_owned(
    mode: u32,
    owned: u32,
    mut map: impl FnMut(u64, usize) -> usize,
) -> Result<[Mapping; 3], i32> {
    if mode != 1 || owned != 1 {
        return Err(-11);
    }
    let mut get = |physical| {
        let mapping = Mapping {
            physical,
            length: PAGE,
            page: map(physical, PAGE) as *const u8,
        };
        if mapping.matches(physical) {
            Ok(mapping)
        } else {
            Err(-6)
        }
    };
    Ok([get(INFRA_PAGE)?, get(PLL_PAGE)?, get(USB_PA)?])
}

/// One-shot boot CPU diagnostic. The caller must enforce the loader handoff.
///
/// # Safety
/// An ownership value of one requires a live, exclusively assigned peripheral
/// with power and PHY held on. The mapper must return uncached device pages.
#[no_mangle]
pub unsafe extern "C" fn cannong_mtu3_probe(
    mode: u32,
    owned: u32,
    mapper: Option<extern "C" fn(u64, usize) -> usize>,
) -> i32 {
    let mut snapshot = Mtu3Snapshot::default();
    unsafe { cannong_mtu3_probe_snapshot(mode, owned, mapper, &mut snapshot) }
}

/// Gated read-only controller probe that also returns the register values it
/// reached. The output's `valid` mask distinguishes unread fields from zero.
///
/// # Safety
/// `output` must be writable and non-overlapping with device mappings. If both
/// gates are granted, the loader must hold the MTU3 power, clocks, and PHY
/// stable and assign the peripheral exclusively to XNU.
#[no_mangle]
pub unsafe extern "C" fn cannong_mtu3_probe_snapshot(
    mode: u32,
    owned: u32,
    mapper: Option<extern "C" fn(u64, usize) -> usize>,
    output: *mut Mtu3Snapshot,
) -> i32 {
    if output.is_null() {
        return -12;
    }
    let mut snapshot = Mtu3Snapshot::default();
    let Some(mapper) = mapper else {
        snapshot.status = -1;
        LAST.store(-1, Ordering::Relaxed);
        unsafe { output.write(snapshot) };
        return -1;
    };
    match map_owned(mode, owned, |pa, len| mapper(pa, len)) {
        Ok([infra, pll, usb]) => unsafe {
            cannong_mtu3_mapped_snapshot(infra, pll, usb, output)
        },
        Err(code) => {
            snapshot.status = code;
            LAST.store(code, Ordering::Relaxed);
            unsafe { output.write(snapshot) };
            code
        }
    }
}

#[test]
fn boot_mapping_requires_both_inputs() {
    for (mode, owned) in [(0, 0), (0, 1), (1, 0), (2, 1), (1, 2)] {
        assert!(matches!(
            map_owned(mode, owned, |_, _| panic!("unexpected mapping")),
            Err(-11)
        ));
    }
    let mut calls = Vec::new();
    assert!(matches!(
        map_owned(1, 1, |pa, size| {
            calls.push((pa, size));
            if pa == PLL_PAGE {
                0
            } else {
                PAGE
            }
        }),
        Err(-6)
    ));
    assert_eq!(calls, [(INFRA_PAGE, PAGE), (PLL_PAGE, PAGE)]);
    let pages = map_owned(1, 1, |pa, _| pa as usize).unwrap();
    assert_eq!(pages.map(|p| p.physical), [INFRA_PAGE, PLL_PAGE, USB_PA]);
}
