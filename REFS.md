# Redmi Note 9T research

The host-only ADT augmenter imports `xnuloader::adt::Node` from the MIT
OneiOS repository at revision
[`b948ddff02bd72a468ff755ec1b44f428212816e`](https://github.com/akshaynexus/OneiOS/tree/b948ddff02bd72a468ff755ec1b44f428212816e/runtime/loader).
The pinned crate supplies Apple Device Tree parsing and serialization; this
port adds only the cannong peripheral properties around that existing code.

The 2026-12-14 Android 15 ADB check reported M2007J22G, cannong, ro.board.platform=mt6853, ro.vendor.mediatek.platform=MT6853, and fts_ts in dumpsys input. ro.soc.model was empty. Verified boot reported orange. A read-only bootloader fastboot query reported `product=cannong`, `unlocked=yes`, `secure=no`, and `is-userspace=no`. The same values were confirmed on 2026-12-15; `version-bootloader=cannong-2b192dee0-20230509092603-20231020174432`. `fastboot boot` support remains unconfirmed because no image was loaded. The 108 GiB data volume is consistent with the [128 GB UFS 2.2 variant](https://www.mi.com/global/product/redmi-note-9t/specs/). The retail SoC is Dimensity 800U with six A55 and two A76 cores and Mali-G57 MC3. The recovery memory node spans 4 GiB but contains reservations. Do not treat it as a contiguous free buffer.

The 2026-12-14 read-only recovery ADB check reported `ro.product.model=Redmi Note 9T`, `ro.product.device=cannon`, and an empty `ro.soc.model`. `/proc/meminfo` reported 3,900,840 kB total RAM and `CmaTotal=CmaFree=458,752 kB` (448 MiB). The live DT's `/reserved-memory/zone-movable-cma-memory` requests `size=0x35000000` and `alloc-ranges=<0xc0000000 0x400000000>`, but has no `reg` property. `/proc/iomem` does not label a CMA interval, and recovery exposes neither `/sys/kernel/mm/cma` nor the CMA debugfs directory. This does not reveal the active CMA base, so the proposed high-memory placement remains blocked. The live DT reports PSCI `compatible=arm,psci-1.0`, `method=smc`, and `enable-method=psci` for all eight CPUs. This records the recovery firmware contract; XNU's SMC calls and PSCI CPU_ON remain untested, so secondary startup stays disabled. The recovery boot arguments report `LCM_name=dsi_vdo_j22_43_03_0c_lcm_drv`; the [public device-tree file list](https://github.com/AOSP-on-Cannon/device_xiaomi_cannon/blob/android-12/proprietary-files.txt#L874) includes a matching `dsi_panel_j22_43_03_0c_vdo_mi.xml` configuration, but identifying the panel maker/specification would require its contents.

On 2026-12-15, the recovery's `/proc/device-tree/chosen/atag,videolfb`
property decoded to primary framebuffer base `0x7be80000`, size
`0x01d80000`, panel name `dsi_vdo_j22_43_03_0c_lcm_drv`, and `islcmfound=1`.
The pinned MT6853 framebuffer driver defines this property as a 64-bit base,
found flag, FPS, VRAM size and panel name, then consumes the base and size
([layout](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/misc/mediatek/video/mt6853/videox/mtkfb.c#L2188-L2194),
[parser](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/misc/mediatek/video/mt6853/videox/mtkfb.c#L2288-L2308)).
Recovery `fb0` reports `virtual_size=1088,7104`, 32 bpp and stride 4352; this
requires `0x01d7c000` bytes, within the tagged `0x01d80000` allocation rounded
to 16 KiB. The observed range is `[0x7be80000,0x7dc00000)`. This is the
recovery's inherited LK video tag and framebuffer configuration, not proof
that the same range is exclusively owned or actively scanned at XNU handoff.
No raw property was saved.

After the fastboot query, `fastboot reboot recovery` returned `OKAY` and ADB recovery reappeared. No image, erase, or flash command was issued.

## Current read-only hardware recheck (2026-12-15)

ADB sees the phone in `recovery`. The direct `getprop` reads in this check
returned `ro.product.model=Redmi Note 9T`, `ro.product.device=cannon`, and
`ro.soc.model=mt6853`; `ro.board.platform` and
`ro.vendor.mediatek.platform` were empty. This confirms the SoC property for
this recovery session; the 2026-12-14 recovery read returned an empty value,
and the earlier capture had non-empty board and hardware properties. Keep the
context of each capture with its values. The earlier capture also reported
`ro.product.name=fox_cannon`. The read-only bootloader query on 2026-12-15
again reported `product=cannong`, `unlocked=yes`, `secure=no`, and
`is-userspace=no`; keep `cannong` as this port's codename and do not treat it
as interchangeable with the recovery product property `cannon`. The query
does not prove `fastboot boot` support.

The live CPU info lists eight ARMv8 cores: six with part `0xd05` and two with
part `0xd0b`. The pinned [MT6853 Linux device tree](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts)
identifies those clusters as Cortex-A55 and Cortex-A76 respectively. MediaTek's
[Dimensity 800U specifications](https://i.mediatek.com/dimensity-800U) specify
six A55 cores up to 2 GHz and two A76 cores up to 2.4 GHz, with a Mali-G57 MC3;
Arm's [Cortex-A comparison](https://developer.arm.com/-/media/Arm%20Developer%20Community/PDF/Cortex-A%20R%20M%20datasheets/Arm%20Cortex-A%20Comparison%20Table_v4.ashx)
lists both core designs as Armv8.2-A. Xiaomi identifies the GPU architecture
as Valhall on its [Redmi Note 9T specs page](https://www.mi.com/global/product/redmi-note-9t/specs/).

The 2026-12-15 recovery `/proc/meminfo` reports 3,900,836 kB total,
3,564,436 kB available, and `CmaTotal=CmaFree=458,752 kB` (448 MiB). Its
`/proc/iomem` exposes 18 discontiguous `System RAM` extents totalling
4,148,035,584 bytes (3.863 GiB) within the DT's 4 GiB envelope
`[0x40000000, 0x140000000)`. The CMA sysfs and debugfs directories are absent;
the DT reservation node still has no `reg` property. This is the running
recovery kernel's resource map, not the LK/fastboot entry handoff, and cannot
establish a safe kernel placement. Dynamic reservations and the proposed
high-memory window remain unresolved.

Recovery's `/reserved-memory/mblock-18-pstore` node is `mediatek,pstore` at
`[0x4d010000,0x4d0f0000)` (base `0x4d010000`, size `0xe0000`). The filtered
recovery command line supplies the same base and size to ramoops, plus
`console_size=0x40000` and `pmsg_size=0x10000`; `/sys/fs/pstore` exposes
`console-ramoops` and `pmsg-ramoops-0`. No pstore contents were read. The
pinned `cannon_defconfig` enables `CONFIG_PSTORE`, `CONFIG_PSTORE_CONSOLE`,
`CONFIG_PSTORE_PMSG`, and `CONFIG_PSTORE_RAM` ([config](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/configs/cannon_defconfig#L431-L434)).
The pinned ramoops driver partitions the region for dump, console, secondary
console, ftrace, and pmsg zones in sequence ([layout](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/fs/pstore/ram.c#L827-L858)).
This is actively owned by the recovery/Linux logging path. Exclude the whole
range from XNU placement and logging; it is not a reusable XNU crash buffer.

The recovery block device `sda` reports vendor `SAMSUNG` and model
`KM5V8001DM-B622` (revision `2302`), and the platform exposes `11270000.ufshci`.
That confirms UFS rather than eMMC. The pinned MT6853 Linux tree describes a
UFSHCI register window at `0x11270000` of size `0x2300`, GIC SPI 105, two
lanes per direction, seven named controller/UniPro/crypto clocks, and an
MPHY window at `0x11fa0000` of size `0xc000`
([controller node](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts#L1205-L1248),
[MPHY node](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts#L1386-L1389)).
The DT marks VCC as a fixed PMIC supply, VCCQ2 as externally supplied, and
VCCQ unsupported. The Linux platform implementation sequences HCI, UniPro,
MPHY, and crypto resets and vendor clocks; it is a GPL-2.0 hardware reference
only, not XNU-ready code ([reset sequence](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/scsi/ufs/mediatek/mt6853/ufs-mtk-platform.c#L510-L595),
[reset register definitions](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/scsi/ufs/mediatek/mt6853/ufs-mtk-platform.h#L40-L74)).
Open Mapple's shared XNU tree has a UFS driver, but it is guarded for MT6781
and expects the bootloader to leave the host initialized; it is not cannong
support. Its optional boot-record and persistent-log writes must not be
carried into this port. See [storage port notes](docs/STORAGE-PORT.md). No
XNU UFS request or iOS storage operation has been verified on cannong.
Xiaomi's [product page](https://www.mi.com/global/product/redmi-note-9t/specs/)
lists 4 GB + 128 GB as UFS 2.2 and 4 GB + 64 GB as UFS 2.1. The
[observed Samsung part's catalog](https://mobileicchecker.com/ic/km5v8001dm-b622/)
associates it with 128 GB UFS 2.1 and 4 GB LPDDR4X;
the apparent revision mismatch is unresolved, so do not assume the runtime
UFS revision from the marketing SKU.

The input device is named `fts_ts`, attached to SPI4 device `spi4.0`; its
device node reports `xiaomi,spi-for-tp` and binds to `touch_xsfer`. This
confirms a FocalTech SPI touch path. The read-only sysfs attribute
`/sys/devices/platform/ts_focal/fts_driver_info` reported FocalTech driver
version `V3.2.3 20201030`, resolution 1080 × 2340, 10 touch points, and live
IC ID `0x872b`. The pinned [cannon_defconfig](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/configs/cannon_defconfig#L485-L487)
enables `CONFIG_TOUCHSCREEN_FTS8719`; its [config](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/input/touchscreen/fts8719/focaltech_config.h#L127-L130)
sets `FTS_CHIP_TYPE=_FT8719`, and the [chip map](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/input/touchscreen/fts8719/focaltech_common.h#L58-L61)
recognizes ID `0x87 0x2b`. The [sysfs show function](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/input/touchscreen/fts8719/focaltech_ex_fun.c#L952-L977)
prints cached probe data; it performs no SPI transfer when read. This confirms
the live controller ID and FTS8719 driver family; no further silicon revision
is exposed.

The read-only recovery device tree identifies SPI4 at `0x11018000`, compatible
with `mediatek,mt6765-spi`, using GIC SPI 163 level-high and the three clocks
`parent-clk`, `sel-clk`, and `spi-clk`. The `spi4.0` child is `xiaomi,spi-for-tp`
on chip-select 0 with a 9 MHz maximum. The live `ts_focal` node reports
`focaltech,fts`, coordinates `(0,0)` through `(1080,2340)`, and ten contacts.
Its GPIO specifiers resolve to local pin 14 for IRQ and pin 15 for reset;
Linux reports them as GPIO 314/315 and IRQ 40, with EINT 14 assigned to
`fts_ts`. These were read from the live recovery tree/sysfs and were not saved
as a device-tree or vendor-file copy. The pinned Linux driver requests a
falling-edge, one-shot IRQ.

For FTS8719, the pinned Linux transport reads through data package `0x3f`.
Its transfer buffers reserve a four-byte prefix, but the bus clocks the initial
package byte, waits 30 μs with chip-select held, then clocks a 62-byte response
plus a two-byte CRC. It leaves 150 μs between chip-select assertions. The
driver's `crckermit` variant uses the CRC-16/MCRF4XX parameters: reflected
polynomial `0x8408` (normal `0x1021`), initial value `0xffff`, and no final xor.
The 62 response bytes follow the buffer's initial `0x01`
marker and form the remaining bytes of the 63-byte report passed to the pure
decoder. Validate transport status and CRC before calling the decoder.
Sources: [SPI transfer and CRC](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/input/touchscreen/fts8719/focaltech_spi.c#L43-L150), [FTS8719 report read](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/input/touchscreen/fts8719/focaltech_core.c#L619-L717), [IRQ mode](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/input/touchscreen/fts8719/focaltech_core.c#L759-L770), and [MT6853 SPI4 node](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts#L5655-L5664).

The 2026-12-15 recovery `getevent -lp` capability list reports `KEY_VOLUMEDOWN`,
`KEY_VOLUMEUP`, and `KEY_POWER` on `mtk-kpd`. Its sysfs device path is
`/sys/devices/platform/10010000.kp`, bound to the `mtk-kpd` driver. The pinned
[MT6853 keypad node](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts#L957-L961)
uses compatible `mediatek,kp`, register range `0x10010000` + `0x1000`, and
GIC SPI 74 edge-rising. This proves the recovery Linux input capabilities and
SoC description. A 2026-12-15 recovery capture from event1 (`mtk-kpd`) recorded
`KEY_VOLUMEUP` down/up and `KEY_VOLUMEDOWN` down/up, each followed by
`SYN_REPORT`. This confirms the Linux event names for the two physical volume
keys; it does not confirm the XNU service or interrupt path.
I decoded the recovery DT's 72-entry `mediatek,kpd-hw-init-map` in memory and
did not save the raw property: hardware bit 0 maps to Linux `KEY_VOLUMEUP`
(115), bit 1 to `KEY_VOLUMEDOWN` (114), and the other matrix entries are
zero. The node reports `mediatek,kpd-hw-pwrkey=8` and
`mediatek,kpd-sw-pwrkey=116`; `cannon_defconfig` enables
`CONFIG_KPD_PWRKEY_USE_PMIC`, and the Linux driver clears matrix entry 8 and
routes the PMIC power-key callback through the `mtk-kpd` input device
([defconfig](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/configs/cannon_defconfig#L230-L235),
[PMIC callback](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/input/keyboard/mediatek/kpd.c#L155-L165),
[PMIC input report](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/input/keyboard/mediatek/mt6853/hal_kpd.c#L176-L194),
[PMIC key exclusion](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/input/keyboard/mediatek/kpd.c#L398-L410)).
Recovery also exposes a separate `uinput-goodix` device with extra key
capabilities; those do not establish additional physical buttons.

The pinned XNU common tree has an `MTKKeypad` service, but its base personality
targets `mediatek,mt6781-keypad` and uses product ID `0x6781`. It reads five
`KP_MEM` registers and gets a bit-to-HID-usage table from ADT `keymap`
([driver notes](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/iokit/Kernel/arm/hid/MTKKeypad.cpp#L1-L18),
[class identity](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/iokit/Kernel/arm/hid/MTKKeypad.cpp#L38-L55),
[ADT keymap use](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/iokit/Kernel/arm/hid/MTKKeypad.cpp#L91-L115)).
The Linux MT6853 HAL reads `KP_MEM1..5` as 16-bit values
([register reads](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/input/keyboard/mediatek/mt6853/hal_kpd.c#L42-L50),
[register offsets and 72-key geometry](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/input/keyboard/mediatek/mt6853/hal_kpd.h#L14-L53)).
Patch `0013-mt6853-keypad.patch` adapts the XNU service for cannong with
16-bit MMIO, the 72-position bitmap, volume mappings for bits 0/1, the
`mediatek,kp` match and a loader ownership gate. It also restores the service
to the development kernel profile. It does not initialize the keypad scan or
interrupt path, and no loader currently grants ownership. This is staged code,
not evidence of an XNU key event. Linux is a GPL-2.0 hardware reference only;
no Linux driver code is copied. Cannong's power key remains separate: Linux
routes it through the PMIC, the configuration selects MT6359P, and the existing
XNU `MT6358Keys` service targets MT6366. Do not copy that service's register or
interrupt assumptions. The realme 8i keymap is board-specific and must not be
copied ([realme ADT](https://github.com/open-mapple/xnu_device_realme_spaced/blob/24708959dce68bd823aa645d5a5d2395a887e506/adt.py#L22-L32),
[MT6366 service](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/iokit/Kernel/arm/hid/MT6358Keys.cpp#L1-L18)).

The pinned MT6853 board tree gives the power key a separate MT6359 PMIC path.
The PMIC interrupt controller enumerates 145 interrupts; its `mt-pmic` child
maps PWRKEY press/release to IDs 48/50 and HOMEKEY press/release to 49/51.
The PMIC interrupt output is GPIO/EINT 118, level high; the separate PMIC
wrapper block has GIC SPI 220 and two windows at `0x10026000` and
`0x10028000` ([SoC wrapper and PMIC node](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts#L905-L940),
[MT6359 interrupt mapping](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6359p.dtsi#L14-L192),
[IRQ numbers](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/include/dt-bindings/mfd/mt6359-irq.h#L67-L70)).
The board Linux IRQ handler emits distinct down/up callbacks for those four
interrupts ([handler](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/misc/mediatek/pmic/mt6359p/v1/pmic_irq.c#L607-L670)).

Some MT6359 key register fields resemble MT6358: PSC interrupt enable/status
registers are at `0x910`/`0x91c`, with press/release bits 0–3. However,
MT6359 `TOPSTATUS` is at `0x02a`, while the existing XNU MT6358 implementation
uses `0x028`; the existing PMIC service also depends on the MT6781 WACS2
wrapper. MT6853 Linux selects a different PMIF `SWINF_2` transaction path
([MT6359 register definitions](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/include/linux/mfd/mt6359p/registers.h#L20-L45),
[MT6359 key fields](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/include/linux/mfd/mt6359p/registers.h#L395-L407),
[MT6853 PMIF register map](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/soc/mediatek/mtk-pmic-wrap.c#L1444-L1490),
[PMIF transaction path](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/soc/mediatek/mtk-pmic-wrap.c#L3050-L3115)).
Patch `0014-mt6853-pmif-read.patch` adds a gated XNU PMIF probe. Its PMIC read
allow-list covers the identity, top status, top interrupt status and PSC key
status registers; it requires a PMIF ownership grant and initialized-state
checks. In that patch alone, there is no PMIC-register write method. It has
not been built or run. Treat Linux as GPL-2.0 hardware reference only.

The Linux PMIC IRQ path clarifies the XNU key-service boundary: GPIO/EINT 118
is the outer active-high PMIC interrupt. Its handler reads top status at
`0x19e`; PSC is group bit 2. The PSC group's status is at `0x91c`, key press
and release occupy bits 0–3, and Linux enables each nested event through the
PSC interrupt-control SET register at `0x912`. It dispatches the named
PWRKEY/HOMEKEY IRQs and writes back the PSC status bits to acknowledge them
([PMIC interrupt wiring](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts#L921-L925),
[MT6359P IRQ layout](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/include/linux/mfd/mt6359p/irq.h#L17-L26),
[top PSC group bit](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/include/linux/mfd/mt6359p/registers.h#L4048-L4054),
[PSC key register and bit layout](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/include/linux/mfd/mt6359p/registers.h#L6436-L6451),
[MT6359 MFD dispatch and acknowledge](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/mfd/mt6358-core.c#L164-L200),
[top-level PMIC group dispatch](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/mfd/mt6358-core.c#L203-L224),
[nested interrupt enable](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/mfd/mt6358-core.c#L227-L247),
[named key interrupts](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6359p.dtsi#L174-L192),
[key callback](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/misc/mediatek/pmic/mt6359p/v1/pmic_irq.c#L607-L670)).

Patch `0015-mt6853-pmic-nubs.patch` moves the existing nested-device-tree nub
helper out of the MT6781-only PMIC wrapper and makes the gated MT6853 PMIF
publish its PMIC children. This enables future matching of the `mt6359-pmic`
and `mt-pmic` nodes without enabling or acknowledging any PMIC interrupt.

Patch `0016-mt6853-powerkey.patch` adds a separate `mp_powerkey=1` plus
four-byte `cannong-powerkey-owned=1` gate on the `mt6359-pmic` child. Its
IOInterruptEventSource must successfully register against EINT 118 before it
touches PMIC interrupt state; the existing EINT service still requires its
own `mp_eint=1` and `cannong-eint-owned=1` grant, while the parent PMIF has
its independent gate. The private PMIF write path accepts only zero writes
to known interrupt-enable registers, write-one-to-clear values for known
interrupt-status registers, and the exact PSC PWRKEY press/release SET mask.
The service disables known interrupt groups, clears observed pending bits,
then enables only PSC power-key press/release and acknowledges those events
through the bounded PMIF transport. It follows Linux's separate press/release
IRQs instead of inferring key state from an unverified TOPSTATUS polarity.
This remains unbuilt and unrun; no loader currently provides any of the three
ownership grants. Enabling the gate also takes over the PMIC interrupt groups
and clears their pending status, so it remains off until that handoff is
explicitly established.

The live `ts_focal` GPIO specifiers point to pin 14 for IRQ and pin 15 for
reset. The pinned MT6853 DT names the pin controller `mediatek,mt6853-pinctrl`,
connects its EINT output to GIC SPI 212, and the pinctrl source sets the MT6853
AP EINT count to 128. Its SPI4 pin functions in the SoC table are GPIO12=MI,
GPIO13=MO, GPIO97=CLK and GPIO98=CSB, function 2. A generic MT6853 touch
overlay selects those same four SPI4 pins, but that overlay describes a
different panel/controller variant; treat these as the SoC mapping to verify,
not evidence that the cannong LK handoff configured them. The connected recovery
tree exposes an `apirq@1000b000` node but no `interrupts` property on that node;
its live Linux interrupt registration reports EINT 14 for `fts_ts`.
References: [MT6853 DT pinctrl/EINT node](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts#L739-L779), [MT6853 EINT limits](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/pinctrl/mediatek/pinctrl-mt6853.c#L1207-L1212), and [SPI4 pin functions](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/pinctrl/mediatek/pinctrl-mtk-mt6853.h#L163-L180).

Recovery I2C enumeration also exposes `aw87519_pa` at `6-0058` and
`aw87359_pa` at `6-0059`. The pinned Linux [MT6853/MT6359 machine driver](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/sound/soc/mediatek/mt6853/mt6853-mt6359.c)
uses those amp families. The [MT6853 device tree](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts#L2901-L2916)
declares the `mt6359-sound` codec and `mt6853-mt6359-sound` card; the machine
driver names the `mt6359-snd-codec-aif1` and `aif2` DAIs. This identifies the
intended codec path as MT6359. Recovery reported no ALSA sound cards, so the
active route and outputs have not been verified there.

The display identity remains `dsi_vdo_j22_43_03_0c_lcm_drv`. The pinned
[panel driver](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/gpu/drm/panel/panel_j22_43_03_0c_vdo.c)
uses compatible `j22_43_03_0c,vdo` and a 1080 × 2340 mode, matching Xiaomi's
6.53-inch display dimensions; its manufacturer is not identified here. The
Linux reference configures four-lane RGB888 DSI video with sync-pulse mode,
low-power packets, EOT, and a non-continuous clock. Its default 60 Hz mode uses
a 184.507 MHz pixel clock with HSA/HBP/HFP 18/22/114 and VSA/VBP/VFP
4/28/120 ([mode and DSI settings](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/gpu/drm/panel/panel_j22_43_03_0c_vdo.c#L451-L459), [DSI link](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/gpu/drm/panel/panel_j22_43_03_0c_vdo.c#L684-L688)). The init path toggles reset high for 5 ms, low for 1 ms, then high for 12 ms; sends sleep-out and waits 120 ms before display-on and another 50 ms. Depending on build options and panel state, prepare also enables positive and negative 5.4 V display-bias rails and LM36273 backlight bias ([init and power sequence](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/gpu/drm/panel/panel_j22_43_03_0c_vdo.c#L140-L219), [reset and DCS sequence](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/gpu/drm/panel/panel_j22_43_03_0c_vdo.c#L326-L352)). This GPL driver is a hardware reference only; no code was copied. The initial port should inherit the LK framebuffer and avoid panel power/reset writes until ownership is established. The
recovery kernel exposes a generic `mediatek,wifi` platform node, but no
runtime Wi-Fi/Bluetooth combo-chip ID was available in this read-only
session, and recovery exposed no WLAN network interface. A public boardview
index for the Redmi Note 9 5G PCB covering M2007J22G/C lists U2402 as
`MT6631N-2047-BFAL` ([boardview index](https://schemcad.com/ru/s/board/Redmi-NoteXXX/Redmi-Note-9-5G)). The page inconsistently labels the SoC elsewhere as MT6873, so use its U2402 identification as a model-specific lead, not direct proof from this handset. The pinned Xiaomi
kernel source narrows the software path: [cannon_defconfig](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/configs/cannon_defconfig#L128-L138) selects
`CONFIG_MTK_COMBO_CHIP_CONSYS_6853`, enables Wi-Fi and Bluetooth, and sets
`MTK_FM_CHIP="MT6631_FM"`; the [connectivity Makefile](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/misc/mediatek/connectivity/Makefile#L50-L58) configures AXI WLAN with
`WLAN_CHIP_ID=6853` and `MTK_COMBO_CHIP=SOC2_2X2`. The [MT6853 platform driver](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/misc/mediatek/connectivity/common/common_main/platform/mt6853.c#L27-L28)
lists primary ADIE `0x6631` and secondary ADIE `0x6635`. Together, the boardview and kernel sources make MT6631N / ADIE `0x6631` the best current chip match for M2007J22G. A live chip-ID observation is still missing, so keep runtime identification and driver initialization unverified. These GPL kernel files are hardware references only. See the [Wi-Fi port notes](docs/WIFI-PORT.md) for the corresponding XNU code, its MT6781 boundary, and the cannong bring-up gates. The Dimensity 800U
provides the integrated 5G modem; no modem or RF path has been tested by XNU.

## Revision inventory

All GitHub entries below use main unless labelled otherwise. These are references, not bundled sources.

### Tracker close-port status evidence (checked 2026-12-15)

The tracker has no UniXNU porting record for `cannong`. Its exact-chip realme
Narzo 30 Pro entry has no XNU repository or per-port record: it lists boot as
in progress, touch as working, and GPU acceleration as broken, all from one
Reddit post. The listed GitHub repo is an Android device tree. Treat these as
porter claims, not independent validation or reusable XNU code
([device page](https://hackios.appaiproxy.com/device/realme-narzo-30-pro),
[source](https://www.reddit.com/r/hackios/comments/1xlq4qr/realme_narzo_30_pro_ios_16716_port)).

The nearest useful Mali-G57 MC2 records are these; every row is a public
tracker entry, not a result observed on cannong:

| Device | Tracker reports | Reuse and limits |
| --- | --- | --- |
| [realme 8i](https://hackios.appaiproxy.com/device/realme-8i) | Open Mapple iOS 16.7.16 release reports native Mali Metal through Panfrost drawing UI and Photos; the tracker also carries an iOS 18.7.10 WIP claim for all cores, full RAM, and dual boot. Its tracker GPU warning says heavy wallpapers may exhaust memory on the 4 GB model. Separate Reddit claims report Wi-Fi, touch/buttons, audio, battery gauge (charging control still incomplete), camera preview at 23 fps, and cellular data/calls/SMS. | Closest Open Mapple driver source and Valhall v9 generation, but the phone is MT6781 and MC2. The tracker `video-encode=works` row has no detail or source, so it is not evidence for the codec path. See the [release post](https://www.reddit.com/r/hackios/comments/1y1vycq/open_mapple_ios_18710_on_mediatek_getting_closer), [hardware follow-up](https://www.reddit.com/r/hackios/comments/1xzh8pi/almost_everything_fixed_on_a_mediatek_phone), and [camera/modem follow-up](https://www.reddit.com/r/hackios/s/Vu5DjUyGjq). |
| [Redmi Note 11 Pro 4G (viva)](https://hackios.appaiproxy.com/device/redmi-note-11-pro) | The tracker marks native Metal and GPU compositing as working on Mali-G57 MC2. The pinned `viva-gpu` README reports the full iOS UI on the GPU and about 37 fps for the heaviest home-screen animation; some Metal features remain missing and GPU faults can blank an app. | Strong same-G57 Valhall job-manager and native iOS Metal reference, with a different MT6781 board and MC2 core count. The userspace repo is GPL-3.0-or-later with a GPL section 7(b) attribution term; review individual files and notices before any reuse. |
| [Galaxy A22 5G](https://hackios.appaiproxy.com/device/a22-5g) | HakiOS reports iOS 16.5 through mtkloader, Mali-G57 MC2 GLES at about 43–52 fps (peaks 58–59), Wi-Fi over CONNSYS, Himax HX83112F touch and buttons. Audio and charging are experimental; camera and cellular are listed broken. | Useful GLES/Panfrost and G57 job-manager reference. Its MT6833 board, controller setup, panel, and power sequencing differ from MT6853. FPS is a repository and Reddit claim, not a cannong measurement. [Pinned branch](https://github.com/nicolascuaces/hakios-xnu-kernel/tree/3d30c12355609cbf28131966371d26f7f65891d7). |

The tracker's `components wifi` query returned no MediaTek/CONSYS component
matching this handset; `components ufs` returned only UniXNU's `ShengUfs`
for an SM8550 controller. Static inspection also found Open Mapple's
MT6781-only XNU UFS driver, but neither result identifies usable MT6853 UFS
support. Keep the populated Wi-Fi ADIE and all iOS radio/storage support
unknown until the hardware path is independently identified and evidenced.
- Tracker same-chip record: the realme Narzo 30 Pro post reports iOS 16.7.16 with eight cores and touch, no GPU acceleration, and substantial remaining work ([source](https://www.reddit.com/r/hackios/comments/1xlq4qr/realme_narzo_30_pro_ios_16716_port)). The poster did not link an XNU repository; the comment asking for one has no reply in the captured thread. Treat this as a progress claim, not reusable code.
- [realme-mediatek-dev/android_device_realme_RMX2117](https://github.com/realme-mediatek-dev/android_device_realme_RMX2117/tree/a716deda1ac142f33826431182ff029009d632b8) — branch `android-14.0`, commit `a716deda1ac142f33826431182ff029009d632b8`; Android device tree only.
- [realme-mediatek-dev/android_kernel_realme_mt6853](https://github.com/realme-mediatek-dev/android_kernel_realme_mt6853/tree/005d1d308c16fc05d80407b61e241397cd4de313) — branch `android-12.0`, commit `005d1d308c16fc05d80407b61e241397cd4de313`; GPL-2.0 Linux hardware reference for the same SoC, not XNU code.
- [open-mapple/manifest](https://github.com/open-mapple/manifest/tree/52602bca8c75bb569e113e365240a60fa6f589e2) — main 52602bca8c75bb569e113e365240a60fa6f589e2
- [open-mapple/xnu_kernel_mediatek_common](https://github.com/open-mapple/xnu_kernel_mediatek_common/tree/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c) — main 9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c
- [open-mapple/xnu_kernel_mediatek_mt6781](https://github.com/open-mapple/xnu_kernel_mediatek_mt6781/tree/801d7681b0d157e2f5751452edc8e76ae2e866ee) — main 801d7681b0d157e2f5751452edc8e76ae2e866ee
- [open-mapple/xnu_device_realme_spaced](https://github.com/open-mapple/xnu_device_realme_spaced/tree/24708959dce68bd823aa645d5a5d2395a887e506) — main 24708959dce68bd823aa645d5a5d2395a887e506
- [open-mapple/mapple_gpu_mali](https://github.com/open-mapple/mapple_gpu_mali/tree/f893fed9bd8ff26daf1a3303e42b96ac29335b8b) — main f893fed9bd8ff26daf1a3303e42b96ac29335b8b
- [Nik300/viva-gpu](https://github.com/Nik300/viva-gpu/tree/4f7836533c286c76c003c371dee40e87e6daa345) — main 4f7836533c286c76c003c371dee40e87e6daa345; iOS Metal userspace for Mali-G57 MC2, based on Mesa Panfrost plus an AIR→NIR translator and a direct Valhall compiler. GPL-3.0-or-later with an additional GPL section 7(b) attribution term; see its `LICENSE` and `NOTICE`.
- [Nik300/ios-viva](https://github.com/Nik300/ios-viva/tree/c92006876896defce18ce5a22868e432aec6ebe1) — branch `viva`, commit c92006876896defce18ce5a22868e432aec6ebe1; MT6781 XNU port and native Mali job-manager driver, especially [patch 0100](https://github.com/Nik300/ios-viva/blob/c92006876896defce18ce5a22868e432aec6ebe1/xnu/patches/0100-viva-gpu-mali.patch). Treat the repository-wide MIT license as insufficient to clear every XNU-derived file for reuse; review file provenance and notices.
- [nicolascuaces/hakios-xnu-kernel](https://github.com/nicolascuaces/hakios-xnu-kernel/tree/3d30c12355609cbf28131966371d26f7f65891d7) — branch a22-5g, commit 3d30c12355609cbf28131966371d26f7f65891d7; Mali-G57 MC2/Panfrost GLES reference. See [GPU port notes](docs/GPU-PORT.md) for reuse limits and license notes.
- [zenithblue-oss/panvk-kbase-android](https://github.com/zenithblue-oss/panvk-kbase-android/tree/cf70e02b918e1864cbcd746a7fefa57b96c673ce) — main cf70e02b918e1864cbcd746a7fefa57b96c673ce; Mali-G57 Valhall-v9 Android kbase/PanVK reference. Build scaffolding MIT; Mesa retains per-file licenses; Arm kbase UAPI headers are GPL-2.0 WITH Linux-syscall-note. Not a native XNU backend.
- [JimVulkan/mali-panvk](https://github.com/JimVulkan/mali-panvk/tree/58f2c55854bd48b18df756edb11f187af9cd2fde) — main 58f2c55854bd48b18df756edb11f187af9cd2fde; Mesa PanVK on Android kbase, including G57 MC2 tests on Helio G99 phones. Repository changes MIT; imported Mesa files retain their licenses. Not a native XNU backend.
- [HaziqDanish211/ZyqDriversMali](https://github.com/HaziqDanish211/ZyqDriversMali/tree/f6f231b994f15addd40a5d40a35b522371d2e720) — main f6f231b994f15addd40a5d40a35b522371d2e720; experimental Android kbase PanVK migration, whose README says the migrated build has not yet been compiled or tested on a Mali-G57 device.
- [akshaynexus/iOSPlus10](https://github.com/akshaynexus/iOSPlus10/tree/146e889430bab755329dde7104cc0fa002f44bfb) — main 146e889430bab755329dde7104cc0fa002f44bfb
- [akshaynexus/OneiOS](https://github.com/akshaynexus/OneiOS/tree/b948ddff02bd72a468ff755ec1b44f428212816e) — main b948ddff02bd72a468ff755ec1b44f428212816e
- Android kernel reference, xiaomi-mt6853-devs/android_kernel_xiaomi_cannon, lineage-20 61923102fe542f96a4a993b78760c975c0b7508f. Review GPL files as hardware references only. Inspect arch/arm64/configs/cannon_defconfig, drivers/input/touchscreen/fts8719, drivers/misc/mediatek/connectivity/common/common_main/platform/mt6853.c, drivers/misc/mediatek/connectivity/Makefile, drivers/gpu/drm/panel/panel_j22_*, drivers/scsi/ufs/mediatek/mt6853/ and sound/soc/mediatek/mt6853/mt6853-mt6359.c.

## Bring-up order and evidence

1. Confirm all memory exclusions, clocks, GICv3 and PSCI on MT6853 before placing an image. The [Narzo 30 Pro](https://hackios.appaiproxy.com/device/realme-narzo-30-pro) is the same SoC and Mali-G57 MC3. Its Reddit source reports touch and eight CPUs on iOS 16.7.16, boot in progress, and no GPU acceleration; no XNU repository is linked. The same-chip Linux repo above is hardware reference only.
2. Keep the console visible on the inherited framebuffer. The realme device.conf uses an unrelated touch driver and writable storage. Do not boot those defaults. Identify the active J22 panel before DSI initialization.
3. Use the MT6853 UFSHCI/MPHY description above to plan a host-driver bring-up after the screen path. The existing Open Mapple UFS driver is MT6781-only and assumes an initialized host; its write and persistent-log paths are excluded. Start with device descriptors and read-only capacity/block reads; keep media writes, UNMAP, format and RPMB disabled. The GPL Linux implementation is a hardware reference only. The Samsung part's UFS revision is still unresolved. See [storage port notes](docs/STORAGE-PORT.md). Then use the observed FTS8719-family ID `0x872b` to guide the native SPI input path. The live keypad map assigns matrix bits 0/1 to volume up/down; power is PMIC-routed. Adapt the XNU keypad width and MT6359P power-key path instead of copying MT6781 values. No writing logs to userdata. iOSPlus10 patch 0367 assumes its own UFS layout. Patch 0360 needs a panic-safe polling transport. Mapple bsd/dev/usb_link.c targets MT6781 MUSB, whereas cannong uses MTU3. Port the transport before enabling UDP 5140 logging or 5141 control. Neither is operational yet; [docs/USB-DEBUG-PORT.md](docs/USB-DEBUG-PORT.md) records the controller gap and implementation gates.
4. Establish CPU rendering before GPU access. Read the device-specific [Mali-G57 MC3 port notes](docs/GPU-PORT.md): the Narzo 30 Pro has the exact MT6853/G57 MC3 and reports no GPU acceleration; Open Mapple's G57 MC2 Metal stack and the A22's G57 MC2 GLES stack are references, not proof for cannong. Patch `0018-mt6853-mali-info.patch` stages a gated, read-only GPU identity capture; `0019-mt6853-gpu-state.patch` stages a separate gated, read-only MFG/clock/bus state inventory. Both are unbuilt and unrun; no loader supplies their ownership grants, and the MFG snapshot does not measure regulator voltage. Review the GPL-3.0-or-later attribution terms before importing `mapple_gpu_mali`; keep APSL and MIT notices on kernel sources.
5. Check HEVC separately for white snapshots. OneiOS kernel/patches/oneios-hosted/codec and runtime/bridges/encoder depend on Android MediaCodec. Native XNU cannot assume an Android host. Record Metal failures, memory pressure and GPU faults separately.
6. Use the MT6853 CONSYS/AXI WLAN configuration as the radio hardware reference, then identify the populated ADIE before adapting Wi-Fi or Bluetooth. Confirm the amplifier and codec path before audio work. Test battery, thermal, radio and camera independently. No iOS subsystem has been proven on this phone.

Tracker CLI reviewed 2026-12-15, SHA-256 b8cc15d64d948d71197ed8754a5a75d3d0d7e00f6b842e9cbc4dcaa97f7a3841. Compared with the prior copy, this revision switches `report-get` and `report-bundle` to `tokenSource().token`.

- [open-mapple/mapple_build](https://github.com/open-mapple/mapple_build/tree/33366bc83038e7c2edb37cd669444f9345259cbd) — main 33366bc83038e7c2edb37cd669444f9345259cbd, MIT. The kernel target uses envsetup.sh and core/mka.sh.
- [open-mapple/mapple_loader](https://github.com/open-mapple/mapple_loader/tree/c716e66bb5f742caed897a6b8751cd95e1b1fb00) — main c716e66bb5f742caed897a6b8751cd95e1b1fb00, MIT. Its MT6781 path zero-fills Mach-O segment memory before copying file data; the cannong loader must preserve this kernel BSS contract.
