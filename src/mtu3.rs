#![cfg_attr(not(test), no_std)]
//! MT6853 board diagnostics, DMA validation, and gated MTU3 EP0 PIO.
//! The caller owns address mapping, power/clock/PHY setup, and exclusive
//! controller ownership before invoking hardware accessors.
use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};

#[path = "fts8719.rs"]
pub mod fts8719;
#[path = "usb.rs"]
pub mod usb;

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
const QMU_RING_MAGIC: u32 = 0x4d33_5152; // "M3QR"
const QMU_RING_SLOTS: usize = 3;
const QMU_RING_SLOT_BYTES: usize = DMA_CACHE_LINE_BYTES;
const QMU_RING_BYTES: usize = QMU_RING_SLOTS * QMU_RING_SLOT_BYTES;
const QMU_RING_PENDING_MAX: u8 = (QMU_RING_SLOTS - 1) as u8;
const QMU_START_LIMIT: u64 = 1 << 32;
// Mach-O's final __bss section is only guaranteed 4 KiB alignment by the
// current linker, so reserve enough extra space to align the usable window.
const DMA_ARENA_STORAGE_BYTES: usize = DMA_ARENA_BYTES + DMA_ARENA_ALIGN - DMA_CHECK_GRANULE;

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
pub extern "C" fn cannong_mtu3_dma_reserve(translate: Option<extern "C" fn(usize) -> u64>) -> i32 {
    let Some(translate) = translate else {
        return -1;
    };
    if DMA_ARENA_PA.load(Ordering::Acquire) != 0 {
        return 0;
    }

    let Some(arena) = (unsafe { dma_arena_ptr() }) else {
        return -2;
    };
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
    let Some(arena) = (unsafe { dma_arena_ptr() }) else {
        return -2;
    };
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
    let Some(base) = (unsafe { dma_arena_ptr() }) else {
        return -5;
    };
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
        let high = (((next_pa >> 32) as u16 & 0x0f) << 4) | ((buffer_pa >> 32) as u16 & 0x0f);
        bytes[2..4].copy_from_slice(&high.to_le_bytes());
        bytes[12..14].copy_from_slice(&(length as u16).to_le_bytes());
        if zero_packet != 0 {
            bytes[15] = QMU_GPD_TX_ZLP;
        }
    } else {
        // RX stores capacity in data_buf_len and address high nibbles in ext_len.
        bytes[2..4].copy_from_slice(&(length as u16).to_le_bytes());
        bytes[14] = (((next_pa >> 32) as u8 & 0x0f) << 4) | ((buffer_pa >> 32) as u8 & 0x0f);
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

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Mtu3QmuSlot {
    buffer_offset: u32,
    buffer_capacity: u32,
    transfer_length: u32,
    active: u32,
}

/// Software-only QMU ring state. Descriptor memory lives in the verified DMA
/// arena, with one GPD in each 64-byte cache line. Three GPDs leave one slot as
/// the CPU-owned sentinel, matching the controller driver's one-reserved-GPD
/// queue convention. This type never accesses MTU3 registers.
#[repr(C)]
pub struct Mtu3QmuRing {
    magic: u32,
    descriptor_offset: u32,
    enqueue: u8,
    dequeue: u8,
    direction: u8,
    pending: u8,
    slots: [Mtu3QmuSlot; QMU_RING_SLOTS],
}

fn qmu_ring_base(ring: &Mtu3QmuRing) -> Option<(u64, usize)> {
    if ring.magic != QMU_RING_MAGIC
        || ring.direction > 1
        || ring.enqueue as usize >= QMU_RING_SLOTS
        || ring.dequeue as usize >= QMU_RING_SLOTS
        || ring.pending > QMU_RING_PENDING_MAX
        || (ring.dequeue as usize + ring.pending as usize) % QMU_RING_SLOTS != ring.enqueue as usize
    {
        return None;
    }
    let active_count = ring.slots.iter().filter(|slot| slot.active == 1).count();
    if active_count != ring.pending as usize || ring.slots.iter().any(|slot| slot.active > 1) {
        return None;
    }
    for step in 0..QMU_RING_SLOTS {
        let index = (ring.dequeue as usize + step) % QMU_RING_SLOTS;
        let slot = ring.slots.get(index)?;
        if (slot.active == 1) != (step < ring.pending as usize) {
            return None;
        }
    }

    let offset = ring.descriptor_offset as usize;
    if offset & (QMU_RING_SLOT_BYTES - 1) != 0
        || offset.checked_add(QMU_RING_BYTES)? > DMA_ARENA_BYTES
    {
        return None;
    }
    let arena_pa = DMA_ARENA_PA.load(Ordering::Acquire);
    if arena_pa == 0 {
        return None;
    }
    let base_pa = arena_pa.checked_add(offset as u64)?;
    let end_pa = base_pa.checked_add(QMU_RING_BYTES as u64)?;
    // The pinned MTU3 QMU start and current-pointer registers are written/read
    // as 32-bit values. Until high queue-address register use is established,
    // keep the descriptor ring below 4 GiB; GPD buffer and next pointers still
    // use their documented 36-bit fields.
    if base_pa & (QMU_RING_SLOT_BYTES as u64 - 1) != 0 || end_pa > QMU_START_LIMIT {
        return None;
    }
    Some((base_pa, offset))
}

unsafe fn qmu_ring_desc(ring: &Mtu3QmuRing, index: usize) -> Option<*mut u8> {
    if index >= QMU_RING_SLOTS {
        return None;
    }
    let (_, offset) = qmu_ring_base(ring)?;
    let arena = unsafe { dma_arena_ptr() }?;
    Some(unsafe { arena.add(offset + index * QMU_RING_SLOT_BYTES) })
}

fn checked_dma_sync(
    offset: usize,
    length: usize,
    operation: u32,
    clean: Option<CacheSync>,
    flush: Option<CacheSync>,
) -> bool {
    cannong_mtu3_dma_sync(offset, length, operation, clean, flush) == 0
}

fn ranges_overlap(a: usize, a_len: usize, b: usize, b_len: usize) -> bool {
    let Some(a_end) = a.checked_add(a_len) else {
        return true;
    };
    let Some(b_end) = b.checked_add(b_len) else {
        return true;
    };
    a < b_end && b < a_end
}

fn qmu_buffer_valid(
    ring: &Mtu3QmuRing,
    buffer_offset: usize,
    buffer_capacity: usize,
    transfer_length: usize,
    zero_packet: u32,
) -> bool {
    if buffer_offset & (DMA_CACHE_LINE_BYTES - 1) != 0
        || buffer_capacity == 0
        || buffer_capacity & (DMA_CACHE_LINE_BYTES - 1) != 0
        || buffer_capacity > u16::MAX as usize
        || buffer_offset
            .checked_add(buffer_capacity)
            .is_none_or(|end| end > DMA_ARENA_BYTES)
    {
        return false;
    }
    let descriptor_start = ring.descriptor_offset as usize;
    if ranges_overlap(
        buffer_offset,
        buffer_capacity,
        descriptor_start,
        QMU_RING_BYTES,
    ) {
        return false;
    }
    if ring.direction == 0 {
        if transfer_length == 0
            || transfer_length > buffer_capacity
            || transfer_length > u16::MAX as usize
            || zero_packet > 1
        {
            return false;
        }
    } else if transfer_length != 0 || zero_packet != 0 {
        return false;
    }
    for slot in &ring.slots {
        if slot.active == 1
            && ranges_overlap(
                buffer_offset,
                buffer_capacity,
                slot.buffer_offset as usize,
                slot.buffer_capacity as usize,
            )
        {
            return false;
        }
    }
    true
}

/// Initialize a three-GPD software ring in the reserved DMA arena. Keep the
/// caller-owned context outside the DMA arena. No MTU3 register is accessed.
/// `direction` is 0 for TX and 1 for RX. A successful ring base is guaranteed
/// to fit the 32-bit QMU start/current-pointer register path reviewed so far.
///
/// Returns 0 on success; -1 for a bad context pointer; -2 before DMA arena
/// reservation; -3 for invalid alignment, range, or physical placement.
///
/// # Safety
/// `ring` must point to writable storage for `Mtu3QmuRing` that is not being
/// accessed concurrently. The caller must own the descriptor bytes until it
/// explicitly starts the QMU.
#[no_mangle]
pub unsafe extern "C" fn cannong_mtu3_qmu_ring_init(
    ring: *mut Mtu3QmuRing,
    descriptor_offset: usize,
    direction: u32,
) -> i32 {
    if ring.is_null() || ring.addr() & (core::mem::align_of::<Mtu3QmuRing>() - 1) != 0 {
        return -1;
    }
    if DMA_ARENA_PA.load(Ordering::Acquire) == 0 {
        return -2;
    }
    let Some(end) = descriptor_offset.checked_add(QMU_RING_BYTES) else {
        return -3;
    };
    if direction > 1 || descriptor_offset & (QMU_RING_SLOT_BYTES - 1) != 0 || end > DMA_ARENA_BYTES
    {
        return -3;
    }
    let arena_pa = DMA_ARENA_PA.load(Ordering::Acquire);
    let Some(base_pa) = arena_pa.checked_add(descriptor_offset as u64) else {
        return -3;
    };
    let Some(end_pa) = base_pa.checked_add(QMU_RING_BYTES as u64) else {
        return -3;
    };
    if base_pa == 0 || base_pa & (QMU_RING_SLOT_BYTES as u64 - 1) != 0 || end_pa > QMU_START_LIMIT {
        return -3;
    }
    let Some(arena) = (unsafe { dma_arena_ptr() }) else {
        return -3;
    };
    let context = ring.addr();
    if ranges_overlap(
        context,
        core::mem::size_of::<Mtu3QmuRing>(),
        arena.addr(),
        DMA_ARENA_BYTES,
    ) {
        return -3;
    }

    unsafe {
        ring.write(Mtu3QmuRing {
            magic: QMU_RING_MAGIC,
            descriptor_offset: descriptor_offset as u32,
            enqueue: 0,
            dequeue: 0,
            direction: direction as u8,
            pending: 0,
            slots: [Mtu3QmuSlot::default(); QMU_RING_SLOTS],
        });
        core::ptr::write_bytes(arena.add(descriptor_offset), 0, QMU_RING_BYTES);
    }
    0
}

/// Return the physical base address to program into the endpoint's QMU start
/// address register. The caller still owns endpoint setup, MMIO, and start or
/// resume sequencing.
///
/// Returns 0 on success; -1 for an invalid pointer; -2 for invalid ring state.
///
/// # Safety
/// `ring` must point to a readable, initialized ring and `out_pa` to aligned,
/// writable storage that does not alias `ring` or DMA-arena storage. The ring
/// must not be modified concurrently.
#[no_mangle]
pub unsafe extern "C" fn cannong_mtu3_qmu_ring_base(
    ring: *const Mtu3QmuRing,
    out_pa: *mut u64,
) -> i32 {
    if ring.is_null()
        || out_pa.is_null()
        || ring.addr() & (core::mem::align_of::<Mtu3QmuRing>() - 1) != 0
        || out_pa.addr() & (core::mem::align_of::<u64>() - 1) != 0
    {
        return -1;
    }
    let ring = unsafe { &*ring };
    let Some((base_pa, _)) = qmu_ring_base(ring) else {
        return -2;
    };
    unsafe { out_pa.write(base_pa) };
    0
}

/// Queue one non-control endpoint buffer in the software QMU ring. TX cleans
/// its buffer; RX flushes its cache lines before device ownership. Descriptor
/// cache lines are synchronized separately around the HWO publication. This
/// function does not start/resume QMU or touch MMIO.
///
/// `transfer_length` is the TX payload size and must be zero for RX. RX uses
/// `buffer_capacity` as the posted receive capacity. `out_slot` receives the
/// descriptor index. After success, the caller must kick the queue and keep
/// the descriptor and buffer unavailable until `ring_reap` returns them.
///
/// Returns 0 on success; -1 for invalid pointers; -2 for an invalid ring;
/// -3 for an invalid or overlapping buffer; -4 when the ring is full or its
/// next descriptor or sentinel is unexpectedly device-owned; -5 when cache
/// synchronization or descriptor preparation fails.
///
/// # Safety
/// The ring and output must be writable and not concurrently accessed. The
/// supplied cache callbacks must implement XNU's PoC operations with
/// completion barriers. `out_slot` must not alias `ring` or DMA-arena storage.
/// The caller must serialize access and ensure the QMU is stopped at its
/// sentinel until this function returns; no device may own the selected
/// descriptor or buffer.
#[no_mangle]
pub unsafe extern "C" fn cannong_mtu3_qmu_ring_enqueue(
    ring: *mut Mtu3QmuRing,
    buffer_offset: usize,
    buffer_capacity: usize,
    transfer_length: usize,
    zero_packet: u32,
    clean: Option<CacheSync>,
    flush: Option<CacheSync>,
    out_slot: *mut u32,
) -> i32 {
    if ring.is_null()
        || out_slot.is_null()
        || ring.addr() & (core::mem::align_of::<Mtu3QmuRing>() - 1) != 0
        || out_slot.addr() & (core::mem::align_of::<u32>() - 1) != 0
    {
        return -1;
    }
    let ring = unsafe { &mut *ring };
    let Some((base_pa, descriptor_offset)) = qmu_ring_base(ring) else {
        return -2;
    };
    if !qmu_buffer_valid(
        ring,
        buffer_offset,
        buffer_capacity,
        transfer_length,
        zero_packet,
    ) {
        return -3;
    }
    let slot = ring.enqueue as usize;
    let sentinel = (slot + 1) % QMU_RING_SLOTS;
    let Some(slot_state) = ring.slots.get(slot) else {
        return -2;
    };
    let Some(sentinel_state) = ring.slots.get(sentinel) else {
        return -2;
    };
    if ring.pending >= QMU_RING_PENDING_MAX || slot_state.active != 0 || sentinel_state.active != 0
    {
        return -4;
    }
    let desc_offset = descriptor_offset + slot * QMU_RING_SLOT_BYTES;
    let Some(desc) = (unsafe { qmu_ring_desc(ring, slot) }) else {
        return -2;
    };
    if !checked_dma_sync(
        desc_offset,
        QMU_RING_SLOT_BYTES,
        DMA_SYNC_FLUSH,
        None,
        flush,
    ) {
        return -5;
    }
    if unsafe { desc.read_volatile() } & QMU_GPD_HWO != 0 {
        return -4;
    }
    let buffer_pa = DMA_ARENA_PA
        .load(Ordering::Acquire)
        .checked_add(buffer_offset as u64);
    let Some(buffer_pa) = buffer_pa else {
        return -3;
    };
    let Some(buffer_end_pa) = buffer_pa.checked_add(buffer_capacity as u64) else {
        return -3;
    };
    if buffer_pa >= QMU_DMA_LIMIT || buffer_end_pa > QMU_DMA_LIMIT {
        return -3;
    }

    let buffer_sync = if ring.direction == 0 {
        DMA_SYNC_CLEAN
    } else {
        DMA_SYNC_FLUSH
    };
    if !checked_dma_sync(buffer_offset, buffer_capacity, buffer_sync, clean, flush) {
        return -5;
    }

    let Some(sentinel_desc) = (unsafe { qmu_ring_desc(ring, sentinel) }) else {
        return -2;
    };
    let sentinel_offset = descriptor_offset + sentinel * QMU_RING_SLOT_BYTES;
    if !checked_dma_sync(
        sentinel_offset,
        QMU_RING_SLOT_BYTES,
        DMA_SYNC_FLUSH,
        None,
        flush,
    ) {
        return -5;
    }
    if unsafe { sentinel_desc.read_volatile() } & QMU_GPD_HWO != 0 {
        return -4;
    }
    let next_pa = base_pa + (sentinel * QMU_RING_SLOT_BYTES) as u64;
    let gpd_length = if ring.direction == 0 {
        transfer_length
    } else {
        buffer_capacity
    };
    if unsafe {
        cannong_mtu3_qmu_prepare_gpd(
            desc,
            next_pa,
            buffer_pa,
            gpd_length as u32,
            ring.direction as u32,
            zero_packet,
        )
    } != 0
    {
        return -5;
    }
    if !checked_dma_sync(
        desc_offset,
        QMU_RING_SLOT_BYTES,
        DMA_SYNC_CLEAN,
        clean,
        flush,
    ) {
        return -5;
    }
    if unsafe { cannong_mtu3_qmu_publish_gpd(desc) } != 0 {
        // The descriptor's ownership state is uncertain; refuse reuse until
        // the caller has stopped the QMU and explicitly reinitialized it.
        ring.magic = 0;
        return -5;
    }
    if !checked_dma_sync(
        desc_offset,
        QMU_RING_SLOT_BYTES,
        DMA_SYNC_CLEAN,
        clean,
        flush,
    ) {
        // A failed post-publication cache operation can leave HWO visible to
        // QMU. Poison the software ring rather than risk reusing that GPD.
        ring.magic = 0;
        return -5;
    }

    let Some(slot_state) = ring.slots.get_mut(slot) else {
        ring.magic = 0;
        return -2;
    };
    *slot_state = Mtu3QmuSlot {
        buffer_offset: buffer_offset as u32,
        buffer_capacity: buffer_capacity as u32,
        transfer_length: if ring.direction == 0 {
            transfer_length as u32
        } else {
            buffer_capacity as u32
        },
        active: 1,
    };
    ring.enqueue = sentinel as u8;
    ring.pending += 1;
    unsafe { out_slot.write(slot as u32) };
    0
}

/// Reap at most one completed GPD using the endpoint's current-pointer value.
/// `current_pa` is the next GPD the QMU would process, matching the pinned MTU3
/// QMU completion path. For RX, the completed data buffer is invalidated before
/// the caller reads it. Return 0 means no completed descriptor; 1 means a slot
/// was returned. This routine performs no MMIO.
///
/// Returns -1 for invalid pointers, -2 for an invalid ring, -3 for a current
/// pointer outside the ring, -4 for inconsistent software state, -5 for cache
/// sync failure, or -6 if a supposedly completed descriptor still has HWO set
/// or reports a length beyond its submitted bound.
///
/// # Safety
/// The ring must be serialized with enqueue and no other CPU may access its
/// descriptors. `out_slot` and `out_length` must be writable, mutually
/// nonoverlapping, and must not alias `ring` or DMA-arena storage.
#[no_mangle]
pub unsafe extern "C" fn cannong_mtu3_qmu_ring_reap(
    ring: *mut Mtu3QmuRing,
    current_pa: u64,
    flush: Option<CacheSync>,
    out_slot: *mut u32,
    out_length: *mut u32,
) -> i32 {
    if ring.is_null()
        || out_slot.is_null()
        || out_length.is_null()
        || ring.addr() & (core::mem::align_of::<Mtu3QmuRing>() - 1) != 0
        || out_slot.addr() & (core::mem::align_of::<u32>() - 1) != 0
        || out_length.addr() & (core::mem::align_of::<u32>() - 1) != 0
    {
        return -1;
    }
    let ring = unsafe { &mut *ring };
    let Some((base_pa, descriptor_offset)) = qmu_ring_base(ring) else {
        return -2;
    };
    let Some(current_offset) = current_pa.checked_sub(base_pa) else {
        return -3;
    };
    if current_offset as usize % QMU_RING_SLOT_BYTES != 0
        || current_offset as usize >= QMU_RING_BYTES
    {
        return -3;
    }
    let current = current_offset as usize / QMU_RING_SLOT_BYTES;
    let distance = (current + QMU_RING_SLOTS - ring.dequeue as usize) % QMU_RING_SLOTS;
    if distance > ring.pending as usize {
        return -4;
    }
    if ring.pending == 0 {
        return if current == ring.dequeue as usize {
            0
        } else {
            -4
        };
    }
    let slot = ring.dequeue as usize;
    if slot == current {
        return 0;
    }
    let Some(slot_state) = ring.slots.get(slot).copied() else {
        return -4;
    };
    if slot_state.active != 1 {
        return -4;
    }

    let desc_offset = descriptor_offset + slot * QMU_RING_SLOT_BYTES;
    if !checked_dma_sync(
        desc_offset,
        QMU_RING_SLOT_BYTES,
        DMA_SYNC_FLUSH,
        None,
        flush,
    ) {
        return -5;
    }
    let Some(desc) = (unsafe { qmu_ring_desc(ring, slot) }) else {
        return -2;
    };
    if unsafe { desc.read_volatile() } & QMU_GPD_HWO != 0 {
        return -6;
    }
    let actual =
        u16::from_le_bytes(unsafe { [desc.add(12).read_volatile(), desc.add(13).read_volatile()] })
            as u32;
    if actual > slot_state.transfer_length {
        return -6;
    }
    if ring.direction == 1 {
        let buffer_offset = slot_state.buffer_offset as usize;
        let buffer_capacity = slot_state.buffer_capacity as usize;
        if !checked_dma_sync(buffer_offset, buffer_capacity, DMA_SYNC_FLUSH, None, flush) {
            return -5;
        }
    }

    unsafe {
        out_slot.write(slot as u32);
        out_length.write(actual);
    }
    let Some(slot_state) = ring.slots.get_mut(slot) else {
        return -4;
    };
    *slot_state = Mtu3QmuSlot::default();
    ring.dequeue = ((slot + 1) % QMU_RING_SLOTS) as u8;
    ring.pending -= 1;
    1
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
        Ok([infra, pll, usb]) => unsafe { cannong_mtu3_mapped_snapshot(infra, pll, usb, output) },
        Err(code) => {
            snapshot.status = code;
            LAST.store(code, Ordering::Relaxed);
            unsafe { output.write(snapshot) };
            code
        }
    }
}

const MTU3_MAC_BASE_IN_PAGE: usize = 0x1000;
const MTU3_EP0_CSR: usize = MTU3_MAC_BASE_IN_PAGE + 0x0100;
const MTU3_RXCOUNT0: usize = MTU3_MAC_BASE_IN_PAGE + 0x0108;
const MTU3_FIFO0: usize = MTU3_MAC_BASE_IN_PAGE + 0x0300;
const MTU3_DEVICE_CONF: usize = MTU3_MAC_BASE_IN_PAGE + 0x0800;

const EP0_SENDSTALL: u32 = 1 << 25;
const EP0_FIFOFULL: u32 = 1 << 23;
const EP0_SENTSTALL: u32 = 1 << 22;
const EP0_DPHTX: u32 = 1 << 20;
const EP0_DATAEND: u32 = 1 << 19;
const EP0_TXPKTRDY: u32 = 1 << 18;
const EP0_SETUPPKTRDY: u32 = 1 << 17;
const EP0_RXPKTRDY: u32 = 1 << 16;
const EP0_CSR_KEEP_MASK: u32 = !(EP0_SENTSTALL | EP0_SETUPPKTRDY | EP0_RXPKTRDY);
const DEVICE_ADDRESS_MASK: u32 = 0x7f << 24;
const DEVICE_ADDRESS_SHIFT: u32 = 24;
const EP0_RESPONSE_BYTES: usize = 88;
const MTU3_SPEED_FULL: i32 = 1;
const MTU3_SPEED_HIGH: i32 = 3;
const MTU3_SPEED_SUPER: i32 = 4;

const EP0_WAIT_NONE: u8 = 0;
const EP0_WAIT_TX: u8 = 1;
const EP0_WAIT_DATAEND: u8 = 2;

pub const MTU3_EP0_WAITING: i32 = 0;
pub const MTU3_EP0_PROGRESS: i32 = 1;
pub const MTU3_EP0_COMPLETE: i32 = 2;
pub const MTU3_EP0_STALLED: i32 = 3;

/// Persistent software state for the one-at-a-time CDC-ECM control endpoint.
/// Its C layout is declared in `include/cannong_usb.h`.
#[repr(C)]
pub struct Mtu3Ep0 {
    config: usb::UsbConfig,
    state: usb::UsbState,
    reply: usb::Ep0Reply,
    transfer: usb::Ep0Transfer,
    response: [u8; EP0_RESPONSE_BYTES],
    active: u8,
    wait: u8,
    no_data: u8,
    reserved: u8,
}

const _: () = assert!(core::mem::size_of::<Mtu3Ep0>() == 144);
const _: () = assert!(core::mem::align_of::<Mtu3Ep0>() == 2);

impl Mtu3Ep0 {
    fn new(config: usb::UsbConfig) -> Self {
        Self {
            config,
            state: usb::UsbState::default(),
            reply: usb::Ep0Reply::default(),
            transfer: usb::Ep0Transfer::default(),
            response: [0; EP0_RESPONSE_BYTES],
            active: 0,
            wait: EP0_WAIT_NONE,
            no_data: 0,
            reserved: 0,
        }
    }
}

/// Validate the CDC identity and initialize an EP0 context. This performs no
/// MMIO. Returns 0 on success, -1 for an invalid identity/configuration, and
/// -2 for null or misaligned pointers.
///
/// # Safety
/// `context` must be writable and `config` readable; their ranges must not
/// overlap.
#[no_mangle]
pub unsafe extern "C" fn cannong_mtu3_ep0_init(
    context: *mut Mtu3Ep0,
    config: *const usb::UsbConfig,
) -> i32 {
    if context.is_null()
        || config.is_null()
        || context.addr() & (core::mem::align_of::<Mtu3Ep0>() - 1) != 0
        || config.addr() & (core::mem::align_of::<usb::UsbConfig>() - 1) != 0
        || core::ptr::eq(context.cast::<u8>(), config.cast::<u8>())
    {
        return -2;
    }
    let config_value = unsafe { config.read() };
    let mut descriptor = [0u8; EP0_RESPONSE_BYTES];
    let valid = unsafe {
        usb::cannong_usb_ecm_config_descriptor(
            &config_value,
            descriptor.as_mut_ptr(),
            descriptor.len(),
        )
    };
    if valid != EP0_RESPONSE_BYTES as i32 {
        return -1;
    }
    unsafe { context.write(Mtu3Ep0::new(config_value)) };
    0
}

unsafe fn ep0_read_fifo(base: *mut u8, output: *mut u8, length: usize) {
    let fifo = unsafe { base.add(MTU3_FIFO0) };
    let mut offset = 0;
    while offset + 4 <= length {
        let word = unsafe { fifo.cast::<u32>().read_volatile() }.to_le_bytes();
        for (index, byte) in word.into_iter().enumerate() {
            unsafe { output.add(offset + index).write(byte) };
        }
        offset += 4;
    }
    if offset < length {
        let word = unsafe { fifo.cast::<u32>().read_volatile() }.to_le_bytes();
        for (index, byte) in word.into_iter().take(length - offset).enumerate() {
            unsafe { output.add(offset + index).write(byte) };
        }
    }
}

unsafe fn ep0_write_fifo(base: *mut u8, input: *const u8, length: usize) {
    let fifo = unsafe { base.add(MTU3_FIFO0) };
    let mut offset = 0;
    while offset + 4 <= length {
        let bytes = unsafe {
            [
                input.add(offset).read(),
                input.add(offset + 1).read(),
                input.add(offset + 2).read(),
                input.add(offset + 3).read(),
            ]
        };
        unsafe { fifo.cast::<u32>().write_volatile(u32::from_le_bytes(bytes)) };
        offset += 4;
    }
    if offset + 2 <= length {
        let bytes = unsafe { [input.add(offset).read(), input.add(offset + 1).read()] };
        unsafe { fifo.cast::<u16>().write_volatile(u16::from_le_bytes(bytes)) };
        offset += 2;
    }
    if offset < length {
        unsafe { fifo.write_volatile(input.add(offset).read()) };
    }
}

unsafe fn mtu3_read32(base: *mut u8, offset: usize) -> u32 {
    let value = unsafe { base.add(offset).cast::<u32>().read_volatile() };
    #[cfg(target_arch = "aarch64")]
    unsafe {
        core::arch::asm!("dmb oshld", options(nostack, preserves_flags));
    }
    #[cfg(not(target_arch = "aarch64"))]
    core::sync::atomic::compiler_fence(Ordering::SeqCst);
    value
}

unsafe fn mtu3_write32(base: *mut u8, offset: usize, value: u32) {
    #[cfg(target_arch = "aarch64")]
    unsafe {
        core::arch::asm!("dmb oshst", options(nostack, preserves_flags));
    }
    #[cfg(not(target_arch = "aarch64"))]
    core::sync::atomic::compiler_fence(Ordering::SeqCst);
    unsafe { base.add(offset).cast::<u32>().write_volatile(value) };
}

unsafe fn ep0_stall(context: &mut Mtu3Ep0, base: *mut u8, csr: u32, ack_setup: bool) -> i32 {
    let mut value = (csr & EP0_CSR_KEEP_MASK) | EP0_SENDSTALL;
    if ack_setup {
        value |= EP0_SETUPPKTRDY;
    }
    unsafe { mtu3_write32(base, MTU3_EP0_CSR, value) };
    context.active = 0;
    context.wait = EP0_WAIT_NONE;
    context.no_data = 0;
    MTU3_EP0_STALLED
}

/// Service at most one EP0 event or packet transition using the inherited
/// MTU3 device state. No clocks, PHY, role, reset, endpoint, or interrupt
/// configuration is changed. Call again when the result is `WAITING` or
/// `PROGRESS`.
///
/// `mode` and `owned` must both be exactly 1, matching the native boot gates.
/// The three pages must be uncached mappings at physical `0x10000000`,
/// `0x1000c000`, and `0x11200000`, respectively. The function rechecks the
/// USB/XHCI, DMA, PLL, IPPC, USB2-port, and VBUS read-only gates before touching
/// EP0. Exclusive MTU3 ownership and stable clocks/PHY must still hold.
///
/// Returns an `MTU3_EP0_*` result, -3/-4/-7/-8/-9/-10 for a failed read-only
/// controller gate, -11 when either caller gate is absent, -12 for invalid
/// mappings/pointers, -13 for invalid controller context, -14 if the pure USB
/// request/transfer logic rejects its state, or -15 for unsupported/mismatched
/// link speed.
///
/// # Safety
/// All mappings must remain valid and exclusively owned for the duration of
/// this call. Their physical bases and 16 KiB lengths must match the declared
/// contract. `context` must have been initialized with
/// `cannong_mtu3_ep0_init` and must not be accessed concurrently.
#[no_mangle]
pub unsafe extern "C" fn cannong_mtu3_ep0_service(
    context: *mut Mtu3Ep0,
    mode: u32,
    owned: u32,
    infra_page: *mut u8,
    pll_page: *mut u8,
    usb_page: *mut u8,
) -> i32 {
    if mode != 1 || owned != 1 {
        return -11;
    }
    if context.is_null()
        || infra_page.is_null()
        || pll_page.is_null()
        || usb_page.is_null()
        || context.addr() & (core::mem::align_of::<Mtu3Ep0>() - 1) != 0
        || infra_page.addr() & (PAGE - 1) != 0
        || pll_page.addr() & (PAGE - 1) != 0
        || usb_page.addr() & (PAGE - 1) != 0
        || infra_page == pll_page
        || infra_page == usb_page
        || pll_page == usb_page
    {
        return -12;
    }

    let infra = Mapping {
        page: infra_page,
        physical: INFRA_PAGE,
        length: PAGE,
    };
    let pll = Mapping {
        page: pll_page,
        physical: PLL_PAGE,
        length: PAGE,
    };
    let usb_mapping = Mapping {
        page: usb_page,
        physical: USB_PA,
        length: PAGE,
    };
    if !infra.matches(INFRA_PAGE) || !pll.matches(PLL_PAGE) || !usb_mapping.matches(USB_PA) {
        return -12;
    }
    let mut snapshot = Mtu3Snapshot::default();
    let link_status =
        unsafe { check_clocked(infra.page, pll.page, usb_mapping.page, &mut snapshot) };
    LAST.store(link_status, Ordering::Relaxed);
    if link_status < 0 {
        return link_status;
    }

    let context = unsafe { &mut *context };
    if context.reserved != 0
        || context.active > 1
        || context.wait > EP0_WAIT_DATAEND
        || context.no_data > 1
    {
        return -13;
    }
    match (link_status, context.config.speed) {
        (0, _) => return MTU3_EP0_WAITING,
        (MTU3_SPEED_FULL, 0) | (MTU3_SPEED_HIGH, 1) => {}
        (MTU3_SPEED_SUPER, _) => return -15,
        _ => return -15,
    }

    let mut csr = unsafe { mtu3_read32(usb_page, MTU3_EP0_CSR) };
    if csr & EP0_SENTSTALL != 0 {
        let value = (csr & EP0_CSR_KEEP_MASK & !EP0_SENDSTALL) | EP0_SENTSTALL;
        unsafe { mtu3_write32(usb_page, MTU3_EP0_CSR, value) };
        return MTU3_EP0_PROGRESS;
    }

    if csr & EP0_SETUPPKTRDY != 0 {
        context.active = 0;
        context.wait = EP0_WAIT_NONE;
        context.no_data = 0;
        let count = unsafe { mtu3_read32(usb_page, MTU3_RXCOUNT0) };
        if count != 8 {
            return unsafe { ep0_stall(context, usb_page, csr, true) };
        }
        let mut bytes = [0u8; 8];
        unsafe { ep0_read_fifo(usb_page, bytes.as_mut_ptr(), bytes.len()) };
        let setup = usb::SetupPacket {
            request_type: bytes[0],
            request: bytes[1],
            value: u16::from_le_bytes([bytes[2], bytes[3]]),
            index: u16::from_le_bytes([bytes[4], bytes[5]]),
            length: u16::from_le_bytes([bytes[6], bytes[7]]),
        };
        let rc = unsafe {
            usb::cannong_usb_ep0_handle(
                &context.config,
                &context.state,
                &setup,
                context.response.as_mut_ptr(),
                context.response.len(),
                &mut context.reply,
            )
        };
        if rc != 0 {
            return unsafe { ep0_stall(context, usb_page, csr, setup.length == 0) };
        }
        context.no_data = (setup.length == 0) as u8;
        let rc = unsafe {
            usb::cannong_usb_ep0_transfer_begin(&mut context.transfer, setup.length, &context.reply)
        };
        if rc != 0 {
            return unsafe { ep0_stall(context, usb_page, csr, setup.length == 0) };
        }
        context.active = 1;

        if context.reply.kind == 1 {
            let value = (csr & EP0_CSR_KEEP_MASK) | EP0_SETUPPKTRDY | EP0_DPHTX;
            unsafe { mtu3_write32(usb_page, MTU3_EP0_CSR, value) };
            return MTU3_EP0_PROGRESS;
        }
    } else if context.active == 0 {
        return MTU3_EP0_WAITING;
    }

    if context.wait == EP0_WAIT_TX {
        if csr & (EP0_TXPKTRDY | EP0_FIFOFULL) != 0 {
            return MTU3_EP0_WAITING;
        }
        if unsafe { usb::cannong_usb_ep0_tx_complete(&mut context.transfer) } != 0 {
            return -14;
        }
        context.wait = EP0_WAIT_NONE;
    } else if context.wait == EP0_WAIT_DATAEND {
        if csr & EP0_DATAEND != 0 {
            return MTU3_EP0_WAITING;
        }
        if unsafe { usb::cannong_usb_ep0_dataend_complete(&mut context.transfer) } != 0 {
            return -14;
        }
        context.wait = EP0_WAIT_NONE;
    }

    // EP0 should have released the prior FIFO packet before its completion
    // transition. Check this before advancing the transfer state so a busy
    // FIFO never leaves an unserviceable in-flight packet in the sequencer.
    if context.reply.kind == 1 && csr & EP0_FIFOFULL != 0 {
        return MTU3_EP0_WAITING;
    }

    let mut step = usb::Ep0PioStep::default();
    if unsafe { usb::cannong_usb_ep0_next(&mut context.transfer, &mut step) } != 0 {
        return -14;
    }
    match step.kind {
        1 => {
            let start = step.offset as usize;
            let length = step.length as usize;
            let Some(end) = start.checked_add(length) else {
                return -14;
            };
            if length > 64 || end > context.reply.length as usize || end > context.response.len() {
                return -14;
            }
            csr = unsafe { mtu3_read32(usb_page, MTU3_EP0_CSR) };
            if csr & EP0_SETUPPKTRDY != 0 {
                return MTU3_EP0_PROGRESS;
            }
            if length != 0 {
                unsafe { ep0_write_fifo(usb_page, context.response.as_ptr().add(start), length) };
            }
            csr = unsafe { mtu3_read32(usb_page, MTU3_EP0_CSR) };
            if csr & EP0_SETUPPKTRDY != 0 {
                return MTU3_EP0_PROGRESS;
            }
            let value = (csr & EP0_CSR_KEEP_MASK) | EP0_TXPKTRDY;
            unsafe { mtu3_write32(usb_page, MTU3_EP0_CSR, value) };
            context.wait = EP0_WAIT_TX;
            MTU3_EP0_PROGRESS
        }
        2 => {
            csr = unsafe { mtu3_read32(usb_page, MTU3_EP0_CSR) };
            if csr & EP0_SETUPPKTRDY != 0 {
                return MTU3_EP0_PROGRESS;
            }
            let mut value = (csr & EP0_CSR_KEEP_MASK) | EP0_DATAEND;
            if context.no_data != 0 {
                value |= EP0_SETUPPKTRDY;
            }
            unsafe { mtu3_write32(usb_page, MTU3_EP0_CSR, value) };
            context.wait = EP0_WAIT_DATAEND;
            MTU3_EP0_PROGRESS
        }
        3 => -14,
        4 => {
            if unsafe { usb::cannong_usb_ep0_commit(&mut context.state, &context.reply) } != 0 {
                return -14;
            }
            if context.reply.action == 1 {
                let address = context.reply.value as u32;
                let device_conf = unsafe { mtu3_read32(usb_page, MTU3_DEVICE_CONF) };
                let value = (device_conf & !DEVICE_ADDRESS_MASK)
                    | ((address & 0x7f) << DEVICE_ADDRESS_SHIFT);
                unsafe { mtu3_write32(usb_page, MTU3_DEVICE_CONF, value) };
            }
            context.active = 0;
            context.wait = EP0_WAIT_NONE;
            context.no_data = 0;
            MTU3_EP0_COMPLETE
        }
        _ => -14,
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
