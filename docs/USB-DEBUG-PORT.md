# Cannong USB debug transport

Status: read-only survey, a gated static DMA arena check, and unconnected QMU
helpers. The kernel has a gated, read-only MTU3 status probe; it does not start
the controller, enumerate over USB, or send packets. Keep `mp_usblink=0` and do not grant the loader
`/chosen/cannong-usb-powered-owned` until peripheral ownership and the power,
clock, PHY, and DMA contracts are established independently.

## Controller boundary

Cannong's device tree binds USB to MediaTek MTU3 (`mtu3_phone`): MAC at
`0x11201000`, IPPC at `0x11203e00`, on the shared `0x11200000` USB/xHCI page.
The host-tested probe in `src/mtu3.rs` checks power/clock status before its
single read-only speed sample. It has no endpoint or packet path.

## Read-only recovery observation (2026-12-14)

The connected recovery environment reported model `Redmi Note 9T`,
`ro.product.device=cannons`, and an empty `ro.soc.model`. The bootloader's
earlier `product=cannong` observation remains the port codename evidence; the
recovery property differs and should not be used by itself to rename the port.
The live MTU3 node is `compatible=mediatek,mt6853-mtu3`, `dr_mode=otg`, with
`sys_ck`, `rel_clk`, `dma_ck`, and `host_ck`, and one PHY named `port0_phy`.
Its node has neither an `iommus` nor a `dma-ranges` property. The platform
device has no `/sys/bus/platform/devices/11201000.mtu3_0/iommu_group` link and
does not appear in the recovery kernel's exposed IOMMU group device lists.
Other MediaTek devices do appear in those groups, so this is evidence against
a standard MTU3 IOMMU attachment, not proof that no SoC address translation
can affect USB DMA.

The filtered recovery kernel log identifies driver `mtu3_phone`, reports U3 IP
version `0x20180724`, `DMA 36bits:1`, and eight TX plus eight RX endpoints. It
reports SuperSpeed as the maximum, then negotiates the connected gadget at
high speed. The recovery kernel config has `CONFIG_USB_MTU3_DUAL_ROLE=y` and
`CONFIG_USB_MTU3_PLAT_PHONE=y`. These readings show what the Linux recovery
driver configures; XNU still needs to choose and validate its own DMA contract.

## XNU DMA allocation route

The staged XNU tree provides a later-startup allocation route through
`IOBufferMemoryDescriptor::inTaskWithPhysicalMask`; existing Mapple Wi-Fi and
GPU code uses it for bounded physical buffers. The Wi-Fi path uses
`performOperation(kIOMemoryIncoherentIOFlush, ...)` for cache synchronization.
That API may block, so it cannot allocate from the early boot or panic path.

For early bring-up, `src/mtu3.rs` reserves 76 KiB of 4 KiB-aligned storage in
the kernel image's BSS and selects a 64 KiB, 16 KiB-aligned subrange at
runtime. This accounts for the current linker reducing `__DATA,__bss`
alignment to 4 KiB. After `arm_vm_init` has bootstrapped the pmap, the
development kernel calls `cannong_mtu3_dma_reserve(ml_vtophys)` only when
`mp_usblink=1`. The helper requires a 4 KiB-aligned storage base, checks every
4 KiB translation, requires physical contiguity and 16 KiB alignment, verifies
the full range fits the controller's 36-bit DMA address space, then publishes
the arena. Kernel-image BSS must be zero-filled by the loader. The pinned Open
Mapple MTK loader does this for each Mach-O segment before copying its file
bytes, but that implementation is MT6781-specific; the cannong loader must
retain the same contract. Failure is recorded in startup stage 15.
`cannong_mtu3_dma_get` returns the arena only after validation succeeds. This
uses memory already owned by the kernel image and touches no USB hardware.
The compiled Rust object currently adds an 80 KiB BSS section including
alignment and metadata space.

Cache synchronization and cache-line ownership for an active QMU ring remain
open. The current USB status probe remains read-only, and no QMU descriptor has
been submitted to hardware.

`src/mtu3.rs` now contains the pure 16-byte GPD formatter
`cannong_mtu3_qmu_prepare_gpd` and the separate ownership-bit publisher
`cannong_mtu3_qmu_publish_gpd`. The formatter validates 36-bit addresses,
descriptor alignment, direction and length; it computes the hardware checksum
while leaving HWO clear. The publisher sets HWO between AArch64 store barriers.
The caller still must synchronize the descriptor body, publish HWO, synchronize
that ownership change, and respect cache-line ownership if the ring is not
coherent. `scripts/mtu3-object.sh out/cannong_mtu3.o` successfully built the
arm64 kernel object on 2026-12-14. This is a compile result only; the helpers
are not connected to a gadget or queue and have not been tested against MTU3.

Open Mapple's existing `bsd/dev/usb_link.c` is a different controller backend.
It targets an MT6781 MUSB controller and T-PHY, selects endpoints through an
indexed register bank, moves bytes through PIO FIFOs, and implements its own
polled EP0 and bulk-endpoint state machines. Its link persona is a vendor bulk
protocol; it is not the CDC-ECM Ethernet gadget expected by iOSPlus10's
`usblog.sh` and `op10tool ctl`. Changing the base address would write the
wrong register layout and cannot make the MUSB path work on cannong.

The pinned MT6853 Linux MTU3 implementation shows the device-side requirements:

* MAC/IPPC discovery, reset, clocks, and PHY initialization are separate
  platform steps (`mtu3_plat.c`, `mtu3_core.c`). Its platform probe sets a
  32-bit DMA mask by default; the phone-specific path may enable 36-bit DMA.
* EP0 handles setup packets and device/configuration descriptors. Non-control
  endpoints are configured from endpoint descriptors (`mtu3_gadget.c`).
* Bulk data is queued through QMU rings of 16-byte GPD descriptors, with DMA
  buffers, checksums, ownership bits, queue start/stop, and completion/error
  handling (`mtu3_qmu.c`). This is not a CPU FIFO copy path.
* Device and QMU interrupts are part of the Linux driver. A panic-safe XNU path
  would need its own bounded polling/completion behavior; the normal interrupt
  path cannot be assumed to run once XNU stops other CPUs.

The Linux source is pinned to
[`6192310`](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/tree/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3)
and declares GPL-2.0. Use it as a hardware and sequencing reference. Do not
copy its implementation into the APSL kernel without a licensing review.

## Reusable debug protocol

iOSPlus10's USB path is CDC-ECM over a DWC3 controller, with an Ethernet link
at `192.168.7.2`; the host configures the USB network interface and receives
kernel log datagrams on UDP 5140. UDP 5141 carries control requests. Its
scripts, host setup, and command formats are controller-independent reference
material, but its DWC3 endpoint/TRB code is not an MTU3 driver. The existing
`op10tool` host CLI can remain the protocol client after a compatible ECM
interface exists.

Mapple's USB link protocol can inform the XNU-side log ring and command
handling, but its custom USB descriptors and MUSB polling code are not wire-
compatible with the iOSPlus10 host path. Keep transport framing separate from
controller operations so the UDP/log command behavior is implemented once
above an MTU3 backend.

References:

* [iOSPlus10 USB driver notes](https://github.com/akshaynexus/iOSPlus10/blob/main/patches/xnu/README-usb.md)
* [iOSPlus10 USB network host setup](https://github.com/akshaynexus/iOSPlus10/blob/main/docs/usb-network.md)
* [iOSPlus10 `usblog.sh`](https://github.com/akshaynexus/iOSPlus10/blob/main/scripts/debug/usblog.sh)
* [Mapple USB link](../port-references/xnu_kernel_mediatek_common/bsd/dev/usb_link.c)
* [Pinned MTU3 QMU implementation](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3_qmu.c)
* [Pinned MTU3 gadget endpoint implementation](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3_gadget.c)
* [Pinned MTU3 platform initialization](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3_plat.c)
* [XNU Wi-Fi DMA allocation example](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/iokit/Kernel/arm/MT6631WiFi.cpp)
* [XNU physically masked descriptor API](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/iokit/IOKit/IOBufferMemoryDescriptor.h)
* [Pinned Open Mapple MTK loader BSS initialization](https://github.com/open-mapple/mapple_loader/blob/c716e66bb5f742caed897a6b8751cd95e1b1fb00/mtk/loader/mtkloader.c#L2914-L2924)

## Work order and exit gates

1. Establish whether LK hands USB to the kernel and document the MT6853 clock,
   reset, PHY, VBUS, and pin/role state. Keep the hardware path read-only until
   the loader can prove exclusive ownership and stable power for the full
   session.
2. Resolve DMA requirements for XNU: physical address width, descriptor and
   buffer alignment, cache coherency/maintenance, and whether the active IOMMU
   translates MTU3 accesses. Allocate and verify descriptor memory before
   starting QMU.
3. Implement a minimal USB 2.0 device path: EP0 enumeration, one CDC-ECM
   function, and QMU bulk/interrupt endpoints. Keep SuperSpeed disabled until
   its PHY and link behavior are separately understood.
4. Add Ethernet framing and the established host IP/UDP protocol. Capture
   early-console output on UDP 5140 and keep the UDP 5141 control server
   bounded and optional.
5. Add panic polling and test reset/disconnect/reconnect behavior. Only then
   can USB be treated as a first-boot diagnostic channel; preserve the volatile
   XNU stage trace as a separate fallback.

No step above has been validated on the phone. There is no MTU3 gadget,
panic-safe transport, USB packet capture, or successful XNU boot yet.
