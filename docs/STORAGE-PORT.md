# Cannong UFS port notes

## Target evidence

The handset exposes a Samsung `KM5V8001DM-B622` UFS device (revision `2302`).
Xiaomi's [128 GB variant](https://www.mi.com/global/product/redmi-note-9t/specs/)
is listed as UFS 2.2, while the [part catalog](https://mobileicchecker.com/ic/km5v8001dm-b622/)
associates this chip with UFS 2.1; the actual UFS revision remains unresolved.
Its MT6853 device tree describes UFSHCI at `0x11270000` (`0x2300` bytes), GIC
SPI 105, two lanes in each direction, controller/UniPro/crypto clocks, and an
MPHY window at `0x11fa0000` (`0xc000` bytes). The DT also records a fixed VCC
supply, externally supplied VCCQ2, and unsupported VCCQ. See the pinned Linux
source links in [REFS.md](../REFS.md).

The Linux MT6853 implementation is useful for register definitions, reset and
clock ordering, and PHY setup. It is GPL-2.0 and remains a hardware reference;
its Linux implementation has not been copied into this APSL XNU tree.

## Code reuse check

The crates.io `ufs-core` crate reads Berkeley UFS/FFS filesystems; it does not
drive Universal Flash Storage hardware or implement UFSHCI transfers
([crate documentation](https://docs.rs/ufs-core/latest/ufs/)). The Linux Rust
`drivers/rufs` work found in the repository search is an RFC under GPL-2.0 and
uses Linux's kernel and DMA APIs, so it is not an import for this IOKit driver
([RFC](https://lore-kernel.gnuweeb.org/rust-for-linux/8733vduwin.fsf@kernel.org/T/)).
Fuchsia publishes a Rust UFSHCI driver and protocol document, but its driver is
tied to Fuchsia DFv2; the protocol document is the reusable hardware reference
([driver overview](https://fuchsia.googlesource.com/fuchsia/+/HEAD/src/devices/block/drivers/ufs/README.md),
[protocol reference](https://fuchsia.googlesource.com/fuchsia/+/HEAD/src/devices/block/drivers/ufs/UFS_SPECIFICATION.md)).
No suitable crates.io or existing port crate was found for the XNU-side UFSHCI
transport, so the cannong controller layer remains original IOKit code and
must keep its grant gates, bounded transfers, and read-only policy.

## Existing Open Mapple XNU code

The shared kernel at
[`9b1d659`](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/bsd/dev/mtk_ufs.c)
contains a UFS block driver, but its compile guard is
`ARM64_BOARD_CONFIG_MT6781` ([guard](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/bsd/dev/mtk_ufs.c#L23)).
The realme 8i device config enables that path and uses the `xnusys` partition
on LUN 2; this proves the implementation is used on that MT6781 board, not on
cannong ([device config](https://github.com/open-mapple/xnu_device_realme_spaced/blob/24708959dce68bd823aa645d5a5d2395a887e506/device.conf#L13-L20)).

The driver provides useful design references: polled SCSI commands, GPT
partition discovery, 4 KiB device blocks exposed as 512-byte BSD sectors,
contiguous DMA storage, explicit cache maintenance, and a bounded UFS request
list takeover. Its initialization requires a `/mapple-ufs` device-tree node
with `reg` ([initialization](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/bsd/dev/mtk_ufs.c#L1032-L1117)).
It checks that HCE and the device/link and transfer-list-ready bits are
already set and that the bootloader left no requests outstanding
([host takeover](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/bsd/dev/mtk_ufs.c#L741-L771)).
It then replaces the transfer-list base and starts a request list. It does
not perform the MT6853 cold-start clock, reset, or MPHY sequence. The device
tree node, DMA reachability, active host state, and cache behavior have not
been established for cannong.

The file is board-gated and cannot be treated as an MT6853 driver by changing
only the build flag. The checked file has no per-file license header; the
repository [README](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/README.md#L9)
and [NOTICE](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/NOTICE#L3-L6)
identify APSL for Apple's files and MIT for ios-sweet/ios-viva additions, but
do not clearly assign terms to this added file. Do not copy its implementation
until that license is established. Keep cannong-specific work in the shared
XNU port and preserve source attribution if reuse is cleared.

## Write paths to exclude

The existing driver defaults to read-only, but `mp_ufsrw=1` enables writes.
Its optional writable path includes a boot-record area and a periodic
persistent console-log ring ([log path](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/bsd/dev/mtk_ufs.c#L1124-L1293)).
The realme 8i device config explicitly passes `mp_ufsrw=1`; those settings are
not suitable here. Cannong must not inherit that argument or these
persistent-write features. Keep block writes, boot records, log persistence,
UNMAP, FORMAT UNIT, and RPMB unavailable. Boot diagnostics must not use
userdata; the external debug transport remains unproven.

## Cannong bring-up gates

1. Keep the controller path unclaimed until the final memory map and XNU page
   allocator establish safe register mappings and physically reachable DMA
   memory. The recovery memory map is not an LK handoff map; DMA placement is
   still unknown.
2. After those ownership conditions are captured, the gated
   `CannongUFSState` probe can take a read-only snapshot of CAP, HCS, HCE,
   UTRLBA/U, UTRLDBR and UTRLRSR. It requires `mp_ufsprobe=1` plus an exact
   `cannong-ufs-state-owned=1` loader grant on `/mapple-ufs`. That grant must
   attest that LK has stopped using the host and its UFSHCI register window
   remains powered and clocked for safe MMIO reads. The probe issues no UIC or
   SCSI command, performs no DMA and writes no register. The UFSHCI state
   fields follow the published
   [UFSHCI register layout](https://cgit.freebsd.org/src/tree/sys/dev/ufshci/ufshci_reg.h?id=1349a733cf2828e0040cabef89eeadc3ff00c40b);
   the MT6853 aperture is from the pinned board DT. This capture can show
   whether the host and transfer list appear initialized and idle; it cannot
   prove that the UFS link is negotiated or that descriptors can be read.
3. Use that observation to resolve whether LK leaves UFSHCI initialized. If it
   does not, derive the MT6853 clock, reset, power, and MPHY sequence from the
   pinned Linux reference. Do not assume the MT6781 bootloader contract.
4. Confirm the `/mapple-ufs` ADT description, UFSHCI address width, request
   descriptor layout, alignment, cache maintenance, and DMA address limit for
   MT6853 before submitting any request.
5. The first native storage implementation should expose read-only discovery:
   controller capability, device descriptors, capacity, and bounded block
   reads. Keep write opcodes and persistent logging out of the cannong path.
6. Only after read-only block access is understood should partition discovery
   and the iOS root-image arrangement be designed. This work remains ahead of
   the FTS8719 input path in the current bring-up order.

The read-only state probe is staged but unbuilt and unrun. No UFS request has
been submitted by XNU on cannong, and no iOS storage operation is verified.
This document records source research and inactive code only.
