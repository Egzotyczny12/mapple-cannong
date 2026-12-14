# Cannong USB debug transport

Status: architecture survey only. The kernel has a gated, read-only MTU3 status
probe; it does not start the controller, enumerate over USB, or send packets.
Keep `mp_usblink=0` and do not grant the loader
`/chosen/cannong-usb-powered-owned` until peripheral ownership and the power,
clock, PHY, and DMA contracts are established independently.

## Controller boundary

Cannong's device tree binds USB to MediaTek MTU3 (`mtu3_phone`): MAC at
`0x11201000`, IPPC at `0x11203e00`, on the shared `0x11200000` USB/xHCI page.
The host-tested probe in `src/mtu3.rs` checks power/clock status before its
single read-only speed sample. It has no endpoint or packet path.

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
