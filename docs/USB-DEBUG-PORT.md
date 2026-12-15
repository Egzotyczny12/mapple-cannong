# Cannong USB debug transport

Status: read-only survey, a gated static DMA arena check, a software-only QMU
ring manager, CDC-ECM request logic, and a gated polled EP0 PIO adapter. The kernel
has a gated, read-only MTU3 status probe, and no startup path calls the new
EP0 service yet. Keep `mp_usblink=0` and do not grant the loader
`/chosen/cannong-usb-powered-owned` until peripheral ownership and the power,
clock, PHY, and DMA contracts are established independently.

## Controller boundary

Cannong's device tree binds USB to MediaTek MTU3 (`mtu3_phone`): MAC at
`0x11201000`, IPPC at `0x11203e00`, on the shared `0x11200000` USB/xHCI page.
The host-tested probe in `src/mtu3.rs` checks power/clock status before its
single read-only speed sample. That probe has no endpoint or packet path.

## Read-only recovery observation (2026-12-14)

The connected recovery environment currently reports model `Redmi Note 9T`,
`ro.product.device=cannon`, `ro.product.name=fox_cannon`, and
`ro.soc.model=mt6853`. An earlier note recorded `cannons`; the direct property
read now says `cannon`. The bootloader's earlier `product=cannong` observation
remains the port codename evidence; these recovery properties are recorded as
reported and do not rename the port.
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

A read-only recovery recheck on 2026-12-15 reports
`/sys/class/udc/musb-hdrc/state=configured` and
`current_speed=high-speed`. The platform device at `11201000.mtu3_0` still
binds to `mtu3_phone`; filtered kernel messages show the role switching to
device mode, pull-up on D+, then reset/disconnect events. `musb-hdrc` is the
recovery UDC's software name, not evidence that the handset uses the MUSB
controller. This confirms USB 2.0 gadget operation in recovery Linux only; it
does not establish the LK-to-XNU state or prove that XNU may take ownership.

## Read-only XNU controller snapshot

The gated XNU probe now returns a `Mtu3Snapshot` alongside its status code.
Its valid mask identifies which values were read before a power/clock check
stopped the sample. It records the two INFRACFG gate words, USBPLL power bits,
IPPC power/reset status, USB2 port state, OTG VBUS-valid state, and MAC device
speed. The MT6853 register definitions identify OTG status bit 9 as VBUS valid
and the U2 port's host, power-down, and disable fields ([pinned Linux header](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3_hw_regs.h#L435-L480)).
Valid-mask bits 0 through 8 correspond, in order, to those two INFRACFG words,
USBPLL power, IPPC status, IPPC USB2 status, IPPC power, IPPC USB2 port, IPPC
OTG status, and MAC device speed.

When explicitly enabled with `mp_usblink=1` and the loader ownership property,
the startup diagnostic prints the status, valid mask, and raw values. It maps
only the reviewed register pages and performs reads; it does not reset or
start MTU3, switch USB role, configure endpoints, or send a packet. The gate
property has no producer yet, so the snapshot remains unavailable until a
future loader can prove the power/clock/PHY handoff. This diagnostic can narrow
first-boot failures but is not a working USB log transport.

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

The host build now wires the arena sync entry point to XNU's existing
`CleanPoC_DcacheRegion` and `FlushPoC_DcacheRegion` routines. MT6853's board
config does not declare `__ARM_COHERENT_IO__` or Apple ARM64 cache behavior;
the generic XNU assembly uses `dc cvac` for clean and `dc civac` for
clean-plus-invalidate, with completion barriers. `cannong_mtu3_dma_sync`
accepts only 64-byte-aligned ranges wholly inside the verified 64 KiB arena.
Startup cleans the whole arena after reservation, but no QMU descriptor or USB
packet is submitted.

For a future queue, clean TX data before giving it to QMU. Clean and invalidate
RX buffers before device ownership, then clean and invalidate again after
completion before the CPU reads them. For GPDs, sync the whole 64-byte line
after preparing the body, publish HWO, and sync that line again before starting
the queue. After completion, sync the line before reading the hardware-updated
descriptor. The second sync is safe only while CPU code leaves the line
untouched during device ownership; a clean cache line can then be invalidated
without writing stale contents over the device's update. Cache lines contain
four 16-byte GPDs, so do not edit or republish one descriptor while QMU owns
another descriptor in the same line. This serial ownership rule still needs a
controller backend and device validation.

`src/mtu3.rs` now contains the pure 16-byte GPD formatter
`cannong_mtu3_qmu_prepare_gpd` and the separate ownership-bit publisher
`cannong_mtu3_qmu_publish_gpd`. The formatter validates 36-bit addresses,
descriptor alignment, direction and length; it computes the hardware checksum
while leaving HWO clear. The publisher sets HWO between AArch64 store barriers.
The range-checked sync helper uses offsets rather than arbitrary addresses and
delegates cache operations to XNU; callers still own queue serialization and
buffer lifetimes. `scripts/mtu3-object.sh out/cannong_mtu3.o` successfully built
the arm64 kernel object on 2026-12-14. The helpers are not connected to a
hardware endpoint or started QMU, and have not been exercised on MTU3.

## Software-only QMU ring manager

`Mtu3QmuRing` adds a small software ring over the validated DMA arena. It uses
three 64-byte-spaced GPDs so each descriptor owns a cache line; one descriptor
is held as the CPU-owned sentinel and two can be pending. Enqueue validates
aligned, nonoverlapping arena buffers, cleans TX data or flushes RX buffers,
formats the GPD, then publishes HWO and synchronizes its cache line. Reap takes
a caller-sampled QMU current pointer, retires completed descriptors whose HWO
bit is clear, and flushes completed RX buffers before returning their actual
length. The ring state, C layout, and exported functions are in
[`include/cannong_usb.h`](../include/cannong_usb.h).

This manager does not map memory, configure endpoints, access MMIO, start,
resume, stop, or interrupt the QMU. Callers must serialize all software access,
keep the ring context outside the DMA arena, keep the QMU stopped at its
sentinel while enqueue prepares a descriptor, and retain ownership of submitted
buffers until reap returns them. A cache-sync failure after HWO publication
poisons the software ring; recovery requires the caller to quiesce the
controller before reinitializing it. The reviewed MTU3
driver programs and samples QMU start/current addresses through 32-bit
register accesses, so this manager constrains its descriptor ring below 4 GiB
until a high-address register path is established. GPD buffer addresses remain
validated against the controller's 36-bit limit. These limits are based on the
pinned [`mtu3_qmu.c`](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3_qmu.c)
and the local DMA contract; the Linux GPL-2.0 implementation remains a
reference and was not copied. The ring manager has only been cross-compiled;
it has not run on the phone or transferred a USB packet.

Open Mapple's existing `bsd/dev/usb_link.c` is a different controller backend.
It targets an MT6781 MUSB controller and T-PHY, selects endpoints through an
indexed register bank, moves bytes through PIO FIFOs, and implements its own
polled EP0 and bulk-endpoint state machines. Its link persona is a vendor bulk
protocol; it is not the CDC-ECM Ethernet gadget expected by iOSPlus10's
`usblog.sh` and `op10tool ctl`. Changing the base address would write the
wrong register layout and cannot make the MUSB path work on cannong.

The pinned MT6853 Linux MTU3 implementation shows the device-side requirements:

* MAC/IPPC discovery, reset, clocks, and PHY initialization are separate
  platform steps (`mtu3_plat.c`, `mtu3_core.c`). The pinned MT6853 source DT
  omits `dma-coherent` on `mtu3_0`, and its platform probe sets a 32-bit DMA
  mask by default; the recovery phone driver separately reports 36-bit DMA.
  The QMU limit follows the phone log. The XNU backend uses explicit cache
  synchronization because its board config does not declare coherent I/O.
  Neither source replaces a native XNU hardware check.
* EP0 handles setup packets and device/configuration descriptors. Non-control
  endpoints are configured from endpoint descriptors (`mtu3_gadget.c`).
* Bulk data is queued through QMU rings of 16-byte GPD descriptors, with DMA
  buffers, checksums, ownership bits, queue start/stop, and completion/error
  handling (`mtu3_qmu.c`). Linux allocates GPD rings with `dma_pool_zalloc`
  and maps request buffers with `usb_gadget_map_request` in
  `mtu3_gadget.c`; those Linux DMA APIs provide the cache/ownership contract
  that XNU must supply independently. This is not a CPU FIFO copy path.
* Device and QMU interrupts are part of the Linux driver. A panic-safe XNU path
  would need its own bounded polling/completion behavior; the normal interrupt
  path cannot be assumed to run once XNU stops other CPUs.

The Linux source is pinned to
[`6192310`](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/tree/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3)
and declares GPL-2.0. Use it as a hardware and sequencing reference. Do not
copy its implementation into the APSL kernel without a licensing review.

## CDC-ECM descriptor and EP0 layer

`src/usb.rs` now builds a USB 2.0 device descriptor and an 88-byte CDC-ECM
configuration descriptor for full-speed or high-speed operation. The function
uses an IAD, CDC control interface, Header/Union/Ethernet functional
descriptors, an interrupt status endpoint, and the data interface's alternate
settings 0 and 1. Bulk max packet size is 64 bytes at full speed and 512 bytes
at high speed. The descriptor shape follows the USB-IF CDC ECM class
specification and was cross-checked against Linux's `f_ecm.c` descriptors; the
Linux implementation is GPL-2.0 and was read as a reference, not copied.

The caller supplies VID, PID, release number, endpoint addresses, speed, power
budget, and a locally administered unicast MAC. The source does not assign a
vendor identity or MAC. Manufacturer, product, and MAC string descriptors are
available; the serial number index is zero. Interface numbers are fixed at 0
(control) and 1 (data) for this single-function configuration.

The EP0 decoder handles device, configuration, string, Device Qualifier, and
Other-Speed Configuration `GET_DESCRIPTOR` requests for its USB 2.0
full/high-speed pairing. The other-speed descriptor is generated from the same
configuration with the opposite speed's bulk packet size and interrupt
interval. It also handles `GET_STATUS`, `SET_ADDRESS`,
`GET/SET_CONFIGURATION`, `GET/SET_INTERFACE`, and CDC
`SET_ETHERNET_PACKET_FILTER`. It returns actions separately from the
response so software state commits only after the control status stage. A
future controller backend must also honor controller-specific staging; for
example, the Linux MTU3 reference programs its address register in its standard
request handler before completing the status stage. Unsupported requests
return a stall result. `GET_STATUS` currently reports zero for supported
recipients; endpoint halt and remote-wakeup feature requests are not
implemented. These routines are exported from the MTU3 Rust object and checked
in the kernel executable. Their `repr(C)` declarations and host-endian
setup-field contract are in [`include/cannong_usb.h`](../include/cannong_usb.h).

The packet sequencer splits IN data into 64-byte packets and emits a required
terminating ZLP. The MTU3 Linux reference sets `EP0_DATAEND` after the final IN
packet and together with setup acknowledgement for requests with no data; the
sequencer therefore emits `STEP_DATA_END` instead of modeling a separate
status packet or waiting for an OUT status packet. It returns FIFO byte offsets
and deferred actions but performs no FIFO access or CSR write. The integration
order is `ep0_handle` → `ep0_transfer_begin` → repeated `ep0_next`; the backend
copies each `STEP_TX_DATA` range to FIFO and reports the packet completion with
`ep0_tx_complete`. It maps `STEP_DATA_END` to the controller operation, waits
for the MTU3 completion indication (the reference observes `EP0_DATAEND`
clearing), then calls `ep0_dataend_complete`. It applies returned software
state only after `STEP_COMPLETE`. No XNU EP0 callback calls this sequence yet.
The source is pinned to Linux commit
[`6192310`](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3_gadget_ep0.c)
and remains a GPL-2.0 hardware reference; its implementation was not copied.

The 88-byte configuration and other-speed descriptors, Device Qualifier,
request decoder, packet sequencer, and polled EP0 PIO adapter compile into the
ARM64 kernel object without Rust runtime imports. The adapter has not been run
with real MTU3 registers or used for a hardware transfer.

## Polled MTU3 EP0 PIO adapter

`cannong_mtu3_ep0_init` validates a caller-supplied USB identity and prepares a
persistent context without MMIO. `cannong_mtu3_ep0_service` performs a bounded
setup, packet, or completion transition per call and never spins while waiting
for hardware. The caller must pass the native mode and ownership gates, supply
uncached 16 KiB mappings for `0x10000000`, `0x1000c000`, and `0x11200000`, and
poll while exclusive ownership remains stable. Each call rechecks the USB,
DMA, PLL, IPPC, port, and VBUS read-only gates before accessing EP0. No code
currently produces the ownership property or calls this service in a running
kernel. The context's USB 2.0 speed must match the controller's negotiated
speed (MTU3 raw speed 1 for full-speed, 3 for high-speed); unknown speed waits,
and SuperSpeed is rejected because this descriptor/EP0 path does not support
it.

The adapter reads exactly eight setup bytes from EP0 FIFO0, decodes the three
little-endian setup words, invokes the existing CDC request decoder, and
applies MTU3's setup acknowledgement and direction bits. It transfers IN data
through FIFO0 using 32-bit words with 16-bit and 8-bit tails, matching the
access widths in the Linux reference. It preserves EP0's write-one-to-clear
status bits when writing the CSR, polls TXPKTRDY/FIFOFULL between packets, and
waits for DATAEND to clear before applying deferred state. SET_ADDRESS updates
U3D_DEVICE_CONF only after that status handshake. Unsupported requests follow
the reference stall path. OUT data requests and malformed setup packets are
stalled; the CDC requests currently implemented need no OUT data stage.

The implementation is in `src/mtu3.rs`, with the persistent context and
function prototypes in `include/cannong_usb.h`. Register offsets and field
definitions follow the pinned [MT6853 MTU3 header](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3_hw_regs.h#L40-L57)
and [EP0 CSR bits](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3_hw_regs.h#L121-L132). FIFO widths follow [Linux's EP0 FIFO helpers](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3_gadget_ep0.c#L86-L124); setup, packet, and status behavior follows [its EP0 state machine](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3_gadget_ep0.c#L520-L760). Address bits are at device configuration register offset `0x800`, bits 30:24 ([reference definition and update](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3_hw_regs.h#L238-L252)). The Linux sources are GPL-2.0 references; no code was copied.

Speed negotiation uses raw MTU3 codes 1=full-speed and 3=high-speed; code 4
is SuperSpeed ([speed enum](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3.h#L143-L145),
[device speed handling](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3_core.c#L598-L622)).

The adapter has been cross-compiled but not called with real MTU3 registers.
It does not initialize MTU3, enable clocks or
PHY, pull up the USB line, configure bulk or interrupt endpoints, or transmit
the CDC-ECM data interface. It therefore is not yet a usable log transport
and must not be enabled without a real exclusive handoff.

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

* [USB-IF CDC class definitions](https://www.usb.org/document-library/class-definitions-communication-devices-12)
* [Linux CDC-ECM gadget descriptors and request handling](https://github.com/torvalds/linux/blob/master/drivers/usb/gadget/function/f_ecm.c) (GPL-2.0 reference; no code copied)
* [iOSPlus10 USB driver notes](https://github.com/akshaynexus/iOSPlus10/blob/main/patches/xnu/README-usb.md)
* [iOSPlus10 USB network host setup](https://github.com/akshaynexus/iOSPlus10/blob/main/docs/usb-network.md)
* [iOSPlus10 `usblog.sh`](https://github.com/akshaynexus/iOSPlus10/blob/main/scripts/debug/usblog.sh)
* [Mapple USB link](../port-references/xnu_kernel_mediatek_common/bsd/dev/usb_link.c)
* [Pinned MTU3 QMU implementation](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3_qmu.c)
* [Pinned MTU3 gadget endpoint implementation](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3_gadget.c)
* [Pinned MTU3 EP0 PIO state machine](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3_gadget_ep0.c)
* [Pinned MTU3 platform initialization](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3_plat.c)
* [XNU Wi-Fi DMA allocation example](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/iokit/Kernel/arm/MT6631WiFi.cpp)
* [XNU physically masked descriptor API](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/iokit/IOKit/IOBufferMemoryDescriptor.h)
* [Pinned Open Mapple MTK loader BSS initialization](https://github.com/open-mapple/mapple_loader/blob/c716e66bb5f742caed897a6b8751cd95e1b1fb00/mtk/loader/mtkloader.c#L2914-L2924)
* [XNU ARM cache maintenance assembly](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/osfmk/arm64/caches_asm.s)
* [XNU ARM cache maintenance declarations](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/osfmk/arm/caches_internal.h)

## Work order and exit gates

1. Establish whether LK hands USB to the kernel and document the MT6853 clock,
   reset, PHY, VBUS, and pin/role state. Keep the hardware path read-only until
   the loader can prove exclusive ownership and stable power for the full
   session.
2. Resolve DMA requirements for XNU: physical address width, descriptor and
   buffer alignment, cache coherency/maintenance, and whether the active IOMMU
   translates MTU3 accesses. Allocate and verify descriptor memory before
   starting QMU.
3. Configure the CDC-ECM bulk and interrupt endpoints through QMU, connect
   the EP0 service to a bounded XNU polling loop, and keep SuperSpeed disabled
   until its PHY and link behavior are separately understood.
4. Add Ethernet framing and the established host IP/UDP protocol. Capture
   early-console output on UDP 5140 and keep the UDP 5141 control server
   bounded and optional.
5. Add panic polling and test reset/disconnect/reconnect behavior. Only then
   can USB be treated as a first-boot diagnostic channel; preserve the volatile
   XNU stage trace as a separate fallback.

The EP0 adapter is unvalidated on the phone. There is no configured MTU3
gadget from XNU, panic-safe transport, USB packet capture, or successful XNU
boot yet.
