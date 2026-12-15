# Cannong platform checks · 2026-12-14

## Interrupts

The local recovery observation for MT6853T records PSCI SMC, GICv3 and timer PPIs 13, 14, 11, 10. The third tuple gives the virtual timer INTID 16 + 11 = 27. The reported 13 MHz still needs comparison with CNTFRQ_EL0 at entry. The MT6853 patch shares Open Mapple's CPU configuration and Group 1 IRQ dispatch, selects 27 and rejects a conflicting timer property. It keeps the MT6781 device drivers disabled. The eight-core single scheduler cluster is an upstream assumption. Secondary CPU startup, redistributor stride and interrupt delivery remain untested.

The patch applies to Open Mapple xnu_kernel_mediatek_common revision 9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c. Changes to Apple XNU files follow APSL 2.0. Preserve upstream APPLE_LICENSE, NOTICE and the MIT notices of dipa-studio and other contributors. The patch changes board selection, timer selection and IRQ dispatch. The separate Makefile target selects cannong in an isolated kernel tree.

## Recovery memory

The archived local observation is loader/mapple/boot/evidence.json at 8c6999eadccead3622e1daef5565dfe8afd0ad08 in the former UniXNU-cannong repository. Keep the observation outside this repository. The audit checks the 4 GiB extent, matches 21 fixed reservations by name and range to the 31 recovery allocations, and merges those allocations with seven reported gaps. This snapshot produced 21 disjoint exclusions covering 770129920 bytes. All remaining space is unclassified. Eleven dynamic requests lack final ownership information. The audit is specific to this capture format and cannot approve placement. Exit 1 indicates invalid input, 2 means placement remains blocked.

Before a boot image can use a load window, capture the loader's actual memory and reservation handoff including its stack, heap, payload, device tree and dynamic allocations. Android 15 shell access to `/proc/iomem` and the live memory property was denied. A read-only recovery shell is accessible, but its `/proc/iomem` and DT still do not expose the active dynamic-CMA base or the fastboot/LK handoff. Do not infer free RAM from this recovery snapshot.

### LK handoff report checker

`cannongctl handoff-check` now accepts the versioned format in
[`docs/HANDOFF-REPORT.md`](docs/HANDOFF-REPORT.md). It requires a complete,
disjoint ownership map across the live DRAM extents, exact assignments for all
dynamic requests, the loader image/stack/heap, initrd and FDT, the XNU segments,
ADT and boot arguments, the LK and XNU entry registers, and the display frame.
It also requires the LK video tag, framebuffer ADT range, and captured active
scanout base to agree on one rounded frame. It rejects gaps, overlaps,
unresolved allocations and entry pointers that disagree with the captured
ranges.

There is no live LK report to feed it. A read-only recovery ADB recheck on
2026-12-15 returned `ro.product.model=Redmi Note 9T`,
`ro.product.device=cannon`, and `ro.soc.model=mt6853`; this confirms the SoC
property for that session but provides no LK memory ownership. The recovery
kernel's memory view cannot establish LK ownership. The checker only validates
internal consistency and does not approve or select a physical load address.

A read-only bootloader probe on 2026-12-15 reached fastboot via `adb reboot
bootloader`: `getvar product=cannong`, `unlocked=yes`, `secure=no`, and
`version-bootloader=cannong-2b192dee0-20230509092603-20231020174432`. No image
was sent, so device support for `fastboot boot` remains unverified. No LK
memory-map or allocation handoff was captured. The recovery kernel's RAM view
cannot establish which ranges LK owns or releases, and the complete loader
handoff requirements remain documented in
[`docs/HANDOFF-REPORT.md`](docs/HANDOFF-REPORT.md).

That recovery recheck reported 3,900,836 kB total RAM, 3,564,436 kB available,
and 448 MiB CMA total/free. `/proc/iomem` still lists 18 discontiguous System
RAM extents; `/sys/kernel/mm/cma` and `/sys/kernel/debug/cma` are absent, and
the live CMA node has no `reg` entry. The active CMA base and all LK-time
dynamic reservation assignments remain unknown.

Recovery reserves `[0x4d010000,0x4d0f0000)` (0xe0000 bytes) as
`mediatek,pstore`. Its filtered command line configures ramoops at that same
base and size, with 0x40000-byte console and 0x10000-byte pmsg zones. The
recovery kernel enables pstore RAM, console, and pmsg support, and exposes
`console-ramoops` and `pmsg-ramoops-0`; no log contents were read. The pinned
ramoops implementation divides the region among dump, console, secondary
console, ftrace, and pmsg areas ([configuration](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/configs/cannon_defconfig#L431-L434),
[zone setup](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/fs/pstore/ram.c#L827-L858)).
Treat the full range as owned by Linux and exclude it from XNU's memory map,
debug logging, and panic storage until a captured bootloader handoff explicitly
proves that it has been released. The current early XNU trace remains volatile;
this reserved area does not provide persistent XNU logging.

## USB

Read-only Android inspection resolved musb-hdrc to the platform device 11201000.mtu3_0 and its driver mtu3_phone. The 2026-12-14 recovery log reports U3 IP 0x20180724, 36-bit DMA enabled, and eight TX/RX endpoints; the active link negotiated high speed. The recovery DT gives `mediatek,mt6853-mtu3`, `dr_mode=otg`, four named clocks and `port0_phy`; it has no `iommus` or `dma-ranges` property, and sysfs exposes no IOMMU group for the platform device. This is evidence against a standard MTU3 IOMMU attachment, but does not rule out other SoC address translation. The diagnostic uses register definitions from drivers/usb/mtu3/mtu3_hw_regs.h at the Linux revision in REFS.md as a hardware reference only. The caller must establish clock and mapping ownership first. The reader ABI takes two unsigned 32-bit arguments (bank, byte offset) and returns a signed 64-bit value, negative on failure. Bank 0 is IPPC and bank 1 is the device MAC. The probe checks power, reset and VBUS before requesting the raw speed field. No callback is installed on hardware. No MMIO or USB packet was sent by this diagnostic.

The next integration needs an MT6853 platform mapping callback and a transport compatible with the host logger. Validate against an independent early console before relying on USB panic capture. The [USB transport note](docs/USB-DEBUG-PORT.md) records the gated BSS DMA validation, XNU cache-sync adapter and QMU formatter, plus the still-missing endpoint/controller path. Mapple's MUSB FIFO transport cannot be retargeted to this controller. No persistent log writes are enabled.

## Kernel target and early console

Patch 0002 adds MT6853 to the XNU machine list and selects ARMv8.2-A with plain arm64. It removes missing MT6781 overlay units from the dedicated build and shares the staged library include rules. Apply it only to the cannong build. The device configuration declares an LK chain for upstream product selection. The kernel target never invokes the loader. Neither an LK handoff nor the suggested command line has been validated.

The boot CPU records up to 2047 bytes of numbered XNU stage labels in initialized kernel data beginning at arm_init. Labels are copied so no temporary pointer survives a translation-table change. Serial initialization followed by kprintf startup triggers replay if serial initialization succeeded. A hang before replay leaves only volatile memory. There is no persistent panic log or functioning USB transport yet.

The first-boot logging references, their device-specific limits, and the MTU3
integration gates are recorded in [docs/BOOT-DEBUG-PORT.md](docs/BOOT-DEBUG-PORT.md).

The framebuffer path requires a future loader to verify exclusive scanout ownership before supplying a 32-bit `cannong-scanout-owned` value of 1 in the mapple-fbcon node. This assertion alone cannot establish ownership. The kernel also checks boot-video agreement, zero offset and rotation, 1080 × 2340 geometry, 32-bit depth, stride, 16 KiB alignment, and a single rounded frame inside the DRAM extent. The handoff report now requires the framebuffer range and active scanout base. No producer sets this property yet. No physical framebuffer address is compiled into the cannong console. See the [display port notes](docs/DISPLAY-PORT.md) for the J22 panel evidence and the decision to retain LK scanout before considering DSI initialization.

Recovery currently carries an LK video tag for framebuffer `[0x7be80000,
0x7dc00000)`; its size is consistent with the recovery `fb0` geometry. This
provides a board-specific starting point, but the XNU scanout gate stays closed
until the loader confirms the range and the display engine's active scan
address at its own handoff. See the observations and pinned parser source in
[`REFS.md`](REFS.md).

On Linux, the upstream product selector and ARM64 Mach-O console compilation succeeded. The standalone host harness exercised replay, copied labels, disabled output, buffer saturation and geometry rejection. Neither the complete kernel nor the serial and framebuffer integration ran on the phone.

### Dynamic request ambiguity

The [Open Mapple loader](https://github.com/open-mapple/mapple_loader/blob/c716e66bb5f742caed897a6b8751cd95e1b1fb00/shim/holes.c) (main, MIT) excludes the DTB, initrd and fixed reservations, rounds outward to 16 KiB, and adds a SPACED-specific connectivity range. Do not copy that range to cannong.

The helper's [`fdt_reserved`](https://github.com/open-mapple/mapple_loader/blob/c716e66bb5f742caed897a6b8751cd95e1b1fb00/shim/fdt.c#L100-L143) reads `reg` entries from direct children of `/reserved-memory`; it does not assign size/`alloc-ranges` requests. The SPACED-only range is hardcoded precisely because its Wi-Fi and CONSYS allocations are not in LK's tree. Cannong's movable-CMA request has no `reg` in the captured recovery DT, so its possible allocation window is not its assigned range. A cannong handoff must carry exact dynamic ownership or keep those ranges unavailable; candidate counts alone cannot approve a load window.

The memory command counts aligned starts for each request in isolation after clipping its allocation windows to DRAM and subtracting the recovery exclusions. Overlapping windows count a start only once. The archived observation gives 38 starts for movable CMA, 82 for connectivity and 79 for Wi-Fi. All eleven requests have multiple candidates. Counts do not model simultaneous allocation, allocator policy or LK ownership. Capture actual assignments or explicit release decisions before using any region. Exit 2 remains intentional.

### Who assigns zone-movable CMA

The connected Android tree listed size, alignment, alloc-ranges, compatible and name under zone-movable-cma-memory, with no reg property. Android denied reading compatible. The following trace describes the pinned Xiaomi kernel source, not a captured LK execution.

* [drivers/of/fdt.c](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/of/fdt.c#L675-L682) records a size-only request with zero initial base and size.
* [drivers/of/of_reserved_mem.c](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/of/of_reserved_mem.c#L276-L300) allocates that request before driver initialization. The default allocator searches memblock within the requested bounds.
* [single_cma.c](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/misc/mediatek/zone_movable_cma/single_cma.c#L130-L152) receives an assigned range if the MediaTek compatible matches. It can return memory to Linux.

This allocation happens in Linux and is not evidence that LK reserved a fixed 720 MiB pool. It also cannot exclude independent firmware claims. The memory audit checks the four-byte recovery initrd bounds against the ramdisk allocation and counts each request twice, with and without the high fixture excluded. Of 38 possible aligned CMA placements, 19 intersect the 992 MiB fixture. No other request intersects it. These counts describe geometry, not probability or actual allocation. The audit still requires separate LK evidence.

### Loader compatibility boundary

The pinned [Open Mapple MTK loader](https://github.com/open-mapple/mapple_loader/blob/c716e66bb5f742caed897a6b8751cd95e1b1fb00/mtk/loader/mtkloader.c#L1-L42) is explicitly for the realme 8i and MT6781. It assumes a contiguous XNU range at `0xc0000000` with length `0x7fffc000`, marks `SOC_IS_MT6781`, and places the system image relative to that range. Its [entry assembly](https://github.com/open-mapple/mapple_loader/blob/c716e66bb5f742caed897a6b8751cd95e1b1fb00/mtk/loader/start.S#L1-L35) expects LK to enter it as a Linux ARM64 Image at `0x40080000`, with MMU and caches off and the DTB in `x0`. These are that board's assumptions, not a confirmed cannong LK contract. Reuse its generic Mach-O/ADT logic only after separating these board constants and entry assumptions; do not carry over its memory window.

Do not run the upstream `mtk/loader/build_fbdiag.sh` image on cannong. Its
`fbdiag.c` identifies itself as an X6826B/MT6768 probe, writes 256-word
patterns at a hard-coded address list that includes `0x140000000` (one-past-end
of cannong's observed DRAM envelope), changes OVL0 state, arms TOPRGU's watchdog,
and resets before chaining Android. The probe addresses and writes are visible
in the [pinned source](https://github.com/open-mapple/mapple_loader/blob/c716e66bb5f742caed897a6b8751cd95e1b1fb00/mtk/loader/fbdiag.c#L121-L133),
[pattern writes](https://github.com/open-mapple/mapple_loader/blob/c716e66bb5f742caed897a6b8751cd95e1b1fb00/mtk/loader/fbdiag.c#L256-L290),
and [MT6768 label](https://github.com/open-mapple/mapple_loader/blob/c716e66bb5f742caed897a6b8751cd95e1b1fb00/mtk/loader/fbdiag.c#L235-L247).
It is a hardware-specific RAM-writing diagnostic, not a read-only handoff
capture. Cannong needs a separate probe that logs observed ranges without
writing arbitrary DRAM or changing display/watchdog registers.

The current [Mu-Silicium status list](https://github.com/Project-Silicium/Mu-Silicium/blob/08427148f2f344615b0106922aefdfaea6f1269c/Status.md) contains no `MT6853`, `cannong`, or Redmi Note 9T entry. This check found no existing Mu-Silicium UEFI port to reuse; it does not rule out an unlisted private experiment. The phone's unlocked bootloader observation also does not prove that `fastboot boot` is implemented. No accepted in-memory boot command or LK handoff capture is available, so image delivery and safe placement stay blocked pending a reviewed MT6853 handoff path.

### MTU3 mapped diagnostic

The [MT6853 device tree](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts) places MAC at 0x11201000 and IPPC at 0x11203e00. Both share the 16 KiB page starting at 0x11200000 with xHCI. The [Linux register definitions](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mtu3_hw_regs.h) served as a hardware reference.

The unsafe C ABI accepts three mappings by value in INFRACFG, APMIXED, USB order. Each mapping uses the C layout `struct mapping { const uint8_t *page; uint64_t physical; size_t length; }` and the function returns int32_t. The caller must already own the device mapping and guarantee stable power, PHY and clocks for the entire call. Geometry checks cannot establish that. A geometry rejection returns -6 without sampling. IPPC checks include device power and USB2 port mode. Host selection, port disable or port power-down return -7 before any MAC read. Only a successful sequence reaches the speed field. The only write is to the kernel status cache. A mock page exercises this path on the host. Patch 0006 supplies the development-only boot CPU caller described below.

The [MT6853 clock definitions](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/clk/mediatek/clk-mt6853.c), [gate polarity](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/clk/mediatek/clk-gate.c) and [USB clock requests](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/usb/mtu3/mt6853/mtu3_hal.c) are Linux references. No Linux code is linked. All pages are distinct 16 KiB mappings. The first page starts at 0x10000000 and contains INFRACFG_AO at offset 0x1000. The second starts at 0x1000c000. The USB page starts at 0x11200000.

The mapped path checks SSUSB and xHCI gate status (-8), AP DMA (-9), then USBPLL power, isolation and enable (-10) before any USB page access. Passing these tests cannot verify PLL lock, clock parent, PHY, regulator or firmware ownership. There are no gate writes. The callback-only sampler expects its caller to have checked clocks separately.

### One-shot USB handoff

The development kernel checks mp_usblink after kprintf initialization and before serial stage replay. Only mode 1 and a four-byte /chosen/cannong-usb-powered-owned value of 1 together permit a sample. This property would require a loader that has independently verified exclusive peripheral ownership and stable regulator, PHY, clocks and mapping access through the sample. No current loader supplies it. Do not set it based on Android or recovery observations. The default configuration keeps mp_usblink=0.

The XNU adapter uses ml_io_map_with_prot with VM_PROT_READ for three permanent device pages. The Rust probe checks both inputs before invoking the mapper. Failure to map a page stops the sequence. Stage 21 records a missing grant or the start of sampling. Stage 22 records completion or refusal. A panic during an MMIO read could leave only stage 21. No interrupt handler, gadget endpoints, clock writes or PHY programming are enabled.

## FTS8719 touch path

The pure Rust FTS8719-family report decoder exports `cannong_fts8719_parse` for a prepared 63-byte FocalTech report buffer and `cannong_fts8719_decode_wire` for raw SPI response bytes. The wire entry point validates the 62-byte report plus the two-byte little-endian CRC trailer. The FocalTech driver calls its CRC routine `crckermit`, but its parameters match CRC-16/MCRF4XX (polynomial `0x1021`, initial value `0xffff`, reflected input/output, xorout `0`). The decoder restores the driver's leading `0x01` software marker and decodes the status nibble `0x9`, ten six-byte point slots, `0xEF` firmware-recovery marker, and 10-point limit. Coordinates, event phase, ID, pressure and area are decoded; this module itself performs no SPI access or input delivery. The Xiaomi/FocalTech Linux GPL-2.0 driver is a protocol reference only; none of its code is copied or linked.

The shared C header ABI is guarded by size and offset assertions. The no-std Rust object has no Rust runtime dependency. The decoder remains the only report parser; XNU calls it through the C ABI.

Source: [pinned FocalTech read/parse path](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/input/touchscreen/fts8719/focaltech_core.c#L619-L717), [report layout constants](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/input/touchscreen/fts8719/focaltech_core.h#L73-L95).

Patch `0012-cannong-fts8719-gpio-spi.patch` adds `CannongFTS8719`, an IOKit
service built on `MappleHIDTouch`. It reads the 62-byte report and CRC through
GPIO software SPI: CS0 on GPIO98, MOSI GPIO13, MISO GPIO12 and clock GPIO97.
It sends `0x3f`, keeps CS asserted for the 30 μs gap, clocks 64 response bytes,
then waits 150 μs after raising CS. The bit clock has a 1 μs half-period delay;
its actual rate also depends on MMIO latency. Mode 0 is assumed from Linux's
default SPI mode and still needs device verification. The driver scales the panel's
1080 × 2340 coordinate grid to Mapple's 1080 × 2400 input range and dispatches
down, move and up events. It reconciles the active contact IDs on every valid
report and releases any previously down ID that is missing, following the
board's configured multitouch Protocol B slot semantics. It does not log report
bytes or coordinates.
The pinned [FTS configuration](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/input/touchscreen/fts8719/focaltech_config.h#L140-L144)
selects Protocol B; its [Linux reporter](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/input/touchscreen/fts8719/focaltech_core.c#L470-L549)
also releases previously active IDs missing from the current frame. The XNU
adaptation follows those slot semantics without copying the Linux code.

`CannongFTS8719::start` returns before mapping GPIO unless `mp_fts=1` and the
GPIO node has a four-byte `cannong-fts-gpio-owned=1` grant. The loader must
only provide this after verifying exclusive ownership of GPIO12/13/97/98,
GPIO14 input, panel power and a running FTS firmware. No current loader grants
it. The class now looks up the separate `fts_ts` nub and tries to register its
falling-edge EINT specifier with `IOInterruptEventSource`; when that nub or its
EINT route is unavailable, it falls back to a 1 ms GPIO14 poll, which can miss
short pulses. Before either path, `configurePins` selects GPIO14 function 0
and input direction. It leaves GPIO15 reset untouched and does not send
firmware or other commands. Whether the controller firmware is running at
native handoff is unknown. This interrupt path is source-only and has not been
built or delivered on the phone.

This is a guarded, unverified GPIO transport, not the MTK hardware SPI/DMA
path. It has not been booted, changed pin muxes, clocked the touch controller,
or delivered an event on the phone. The bit order, line timing, firmware state,
polling behavior and coordinate orientation still need device evidence. The
unstripped ARM64 Mach-O kernel built on 2026-12-14 has SHA-256
`1154772e3d249dc75d14bc131a4325f986d8f6fae730004b8d0a0811e7089e9a`; its
symbols include `CannongFTS8719::start` and the Rust wire decoder. The kernel
checker reports no physical placement. Touch remains unknown until a safe
loader handoff and a captured phone event.

Sources: [pinned FTS SPI framing and CRC](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/input/touchscreen/fts8719/focaltech_spi.c#L39-L105), [FTS report read](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/input/touchscreen/fts8719/focaltech_core.c#L575-L666), [SPI4 device tree node](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts#L5655-L5664), and [MT6853 SPI4 pin functions](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/pinctrl/mediatek/pinctrl-mtk-mt6853.h#L163-L180).

## MT6853 physical buttons

The 2026-12-15 recovery `getevent -lp` and live keymap identify volume up and
volume down on the MTK keypad matrix at `0x10010000`, bits 0 and 1. A separate
recovery capture recorded down/up events for both volume keys from event1
(`mtk-kpd`). This confirms Linux input only; no XNU event was captured. The
Linux configuration routes power through the PMIC, although it is published
on the same `mtk-kpd` input device. The decoded mapping and sources are in
[`REFS.md`](REFS.md); no raw DT property was saved.

Patch `0013-mt6853-keypad.patch` adapts the existing XNU service to the
`mediatek,kp` provider, reads the five `KP_MEM` registers as 16-bit values, and
maps the observed matrix bits 0/1 to volume up/down. It restores the source to
the development kernel profile after patch `0003` excluded it. The service
returns before mapping hardware unless `mp_keypad=1` and the provider carries
an exact four-byte `cannong-keypad-owned=1` grant; it then accepts only
physical base `0x10010000` and a range of at least `0x18`. The current loader
sets neither gate. A future loader may grant it only after confirming keypad
scan state, GIC ownership and SPI 74 routing, plus exclusive ownership of the
register range. Startup initializes its cleanup state before checking the gate
and removes the interrupt event source only if the work loop accepted it. No
key event has been captured under XNU, so the code is unverified and the
tracker state stays unknown.

Power remains a separate path. The MT6359P device tree maps PWRKEY press and
release to PMIC IRQs 48/50 and routes the PMIC interrupt output through GPIO/
EINT 118; the PMIF wrapper uses windows at `0x10026000` and `0x10028000`.
Its PSC key interrupt fields are similar to MT6358, but MT6359 `TOPSTATUS`
is at `0x02a` instead of the `0x028` used by the existing XNU MT6366 service.
More importantly, the existing XNU wrapper uses the MT6781 WACS2 path, while
MT6853 requires its PMIF `SWINF_2` transaction interface. Patch
`0014-mt6853-pmif-read.patch` stages a read-only PMIC probe with an allow-list
for identity and status registers, bounded FSM waits, exact mapping checks,
and both `mp_pmif=1` and a four-byte `cannong-pmif-owned=1` grant. The loader
must also prove exclusive ownership, active clocks, and stable access to the
PMIF resources. The service checks the LK initialized state before issuing
reads. Those reads still require PMIF command/ack MMIO writes.

Patch `0015-mt6853-pmic-nubs.patch` shares the existing device-tree child
publisher with MT6853 so the gated PMIF service can expose the PMIC subtree.
Patch `0016-mt6853-powerkey.patch` adds a separate service gate for the
MT6359P power key. It first registers the PMIC child on EINT 118, then uses a
restricted PMIF write path to disable the known PMIC interrupt groups, clear
their pending status, and enable only PWRKEY press/release. Linux's distinct
press/release IRQ behavior drives the HID events; no TOPSTATUS polarity is
assumed. This code has not been built or run. No loader grants PMIF, EINT, or
power-key ownership, so the key path remains inactive. Startup records whether
the EINT event source attached successfully, so failure releases it without
trying to remove an unattached source. Exact sources and IRQ details are in
[`REFS.md`](REFS.md).

The pinned MT6853 DT routes the pin controller's EINT output to GIC SPI 212;
MT6853 exposes 128 AP EINT lines. Cannong patch `0009-mt6853-eint.patch`
extends the common XNU `MTKEINT` controller to recognize the memory-bearing
`mediatek,apirq` node and line count, and includes the source in the ARM64
kernel build. The separate `pio` pinctrl node points to the EINT range through
`reg_base_eint` and has no direct `reg`; it cannot supply the controller's
register map as memory index 0. `MTKEINT` returns before mapping or reading
registers unless `mp_eint=1` and the provider has a four-byte
`cannong-eint-owned=1` property. If enabled later, it accepts only memory
index 0 at `0x1000b000` with at least 0x1000 bytes.

Patch `0010-mt6853-gic.patch` adds the common `MappleGIC` driver and its
MT6853 service match. It returns before mapping hardware or installing the
SPI dispatcher unless `mp_gic=1` and the provider has a four-byte
`cannong-gic-owned=1` property. It accepts only the GIC distributor at
`0x0c000000` with at least 0x40000 bytes. These gates stay closed: the loader
currently supplies neither property nor boot argument. The loader must
independently establish exclusive ownership before setting either property;
the assertions themselves are not proof of ownership.

This adds the gated interrupt-controller path only; MT6853 GPIO and pinmux
control are still absent. The native ADT must publish a memory-bearing EINT
node with a unique `AAPL,phandle`, `interrupt-controller`,
`#interrupt-cells = <2>`, and its parent GIC SPI 212 level-high specifier.
The FTS service's own nub must carry the EINT child specifier `<14 2>` and the
matching `interrupt-parent`; XNU's `IOInterruptEventSource` registers against
the nub carrying that specifier. The FTS driver remains matched on the GPIO
controller for MMIO and must use the separate `fts_ts` nub as its interrupt
provider. Patch `0012` now attempts that route and retains its timer fallback.
The pinned Linux DT connects the pinctrl output to GIC SPI 212 and gives
`apirq` the EINT `reg`; the live recovery `apirq` node has no parent
`interrupts` property. The loader must construct and validate the native ADT
route while preserving the GIC distributor resource. No EINT/GPIO interrupt
has been delivered on the phone.

The 2026-12-14 `make linux-build` compiled and linked both `MappleGIC` and
`MTKEINT` into the unstripped ARM64 kernel. SHA-256:
`41abc643c11f73d7014db852c5affa6a4de28ccbdc8d278976ecd60d5b1beccd`.
This verifies compilation and linkage only; it does not exercise either gate
or prove that the provider, mappings, or parent interrupt work.

Patch `0011-mt6853-gpio-probe.patch` adds a one-shot, read-only pin-state
probe for GPIO 12/13/97/98 (SPI4) and 14/15 (FTS IRQ/reset). It returns before
mapping unless `mp_gpio=1` and the provider has a four-byte
`cannong-gpio-read-owned=1` property. It accepts only memory index 0 at
`0x10005000` with at least 0x1000 bytes, then reads mode registers `0x310` and
`0x3c0`, direction `0x000`, and input `0x200`. It logs the decoded states and
performs no writes. No loader supplies the grant, so no pin state has been
read by XNU. The register tables are based on the GPL-2.0 Linux pinctrl source
as hardware reference only; no Linux code is copied or linked.

The 2026-12-14 `make linux-build` compiled and linked
`CannongGPIOProbe::start` with the GIC and EINT services. SHA-256 of the
unstripped ARM64 kernel: `14701b2c86df1962456514cd72401b6b7b6662866222af2ff45d31e2e05005e9`.
This verifies compilation and linkage only; the probe has not read hardware.
Read-only recovery exposes no `/sys/kernel/debug` mount, so it provides no
pinctrl debug snapshot to compare; the active mux state remains unknown.

The live recovery tree exposes `mediatek,apirq` at `0x1000b000` and generic
`mediatek,gpio`; the pinned MT6853 Linux DT represents GPIO and EINT through
the pinctrl node, with separate GPIO/EINT phandle targets. The SoC pin table
assigns SPI4 to GPIO12/13/97/98 function 2, but the live cannong DT and LK
handoff do not prove those muxes are set when XNU starts. The checked-in MT6853
ADT fixture still contains only the GIC under `arm-io`. A new host-only
`cannongctl adt-add-peripherals` command can augment a supplied ADT with the
GPIO, keypad, EINT, SPI4 and FTS nodes, the PMIC interrupt route, the recovery
framebuffer candidate, and the UFSHCI aperture used by the read-only state
probe. It is an offline property editor, not a production ADT builder or
loader, and it has not been run on a production ADT. The utility does not set
GPIO/keypad/EINT/PMIF/power-key/scanout/UFS ownership grants or alter boot
arguments.
Thus the current GPIO and touch IOKit personalities still cannot match at boot
from any artifact in this repository. The touch driver expects a separately
published `fts_ts` nub with an EINT specifier while retaining its GPIO provider
for the bit-banged SPI transport. A production loader must establish the LK
handoff and exclusive block ownership before supplying grants.

Sources: [MT6853 GIC node and distributor range](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts#L515-L526), [MT6853 controller nodes and interrupt route](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts#L739-L779), [EINT line count](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/pinctrl/mediatek/pinctrl-mt6853.c#L1207-L1212), [SPI4 pin functions](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/pinctrl/mediatek/pinctrl-mtk-mt6853.h#L163-L180), and the [pinned XNU GIC/EINT sources](https://github.com/open-mapple/xnu_kernel_mediatek_common/tree/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/iokit/Kernel/arm).

The register offsets and write semantics were checked against Linux's
[MTK EINT driver](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/pinctrl/mediatek/mtk-eint.c)
(GPL-2.0 hardware reference only; no Linux code is copied or linked).
The GPIO mode, direction and input offsets and SPI4 pin functions were
checked against the [MT6853 pinctrl register tables](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/pinctrl/mediatek/pinctrl-mt6853.c#L21-L74)
and [pin descriptions for GPIO12-15](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/pinctrl/mediatek/pinctrl-mtk-mt6853.h#L158-L190)
and [GPIO97/98](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/pinctrl/mediatek/pinctrl-mtk-mt6853.h#L1055-L1068).

XNU service references at the pinned base revision:
[MappleHIDTouch API](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/iokit/Kernel/arm/hid/MappleHIDTouch.h),
[digitizer event path](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/iokit/Kernel/arm/hid/MappleHID.cpp#L399-L508),
[different ILI7807S driver](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/iokit/Kernel/arm/hid/ILI7807S.cpp).

## Mali-G57 GPU information capture

The pinned MT6853 device tree describes a Mali aperture at `0x13000000` of
size `0x4000`, with GPU, MMU, JOB, EVENT and PWR interrupts on GIC SPIs
364–368. The host ADT editor now adds this node but refuses to add the
`cannong-gpu-info-owned` grant. Patch `0018-mt6853-mali-info.patch` adds a
default-off service that validates the mapped range and reads only the Mali
ID, feature, and present-mask registers. It requires both
`mp_gpu_info=1` and the exact four-byte grant; no current loader supplies
either. A future loader must independently establish exclusive register
ownership and that the GPU is already powered and clocked. The probe does not
enable clocks, change power domains, configure interrupts, reset the GPU, or
submit jobs. It is not built or run, so cannong's live GPU identity and
handoff state remain unknown.

Sources: [pinned MT6853 GPU node](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts#L3091-L3135), [Open Mapple's Valhall register definitions](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/iokit/Kernel/arm/MappleGPU.cpp#L56-L99).
