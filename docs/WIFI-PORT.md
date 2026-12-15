# Cannong Wi-Fi port notes

## Hardware evidence

The target is Redmi Note 9T M2007J22G (`cannong`), with MT6853. The recovery
tree exposes a generic `mediatek,wifi` node but no WLAN interface or runtime
combo-chip ID. The pinned Xiaomi kernel enables `CONFIG_MTK_COMBO_CHIP_CONSYS_6853`,
uses `WLAN_CHIP_ID=6853` and `MTK_COMBO_CHIP=SOC2_2X2`, and lists CONSYS ADIE
IDs `0x6631` and `0x6635` in its MT6853 platform source.

A public boardview index for the Redmi Note 9 5G PCB covering M2007J22G/C lists
U2402 as `MT6631N-2047-BFAL`. This makes MT6631N the strongest model-specific
candidate and aligns with ADIE `0x6631`. The site labels the SoC inconsistently
in other sections, and no chip ID has been read from this handset. Keep the
match provisional until a target-specific observation confirms it. No board
files or vendor firmware are included.

Sources: [boardview index](https://schemcad.com/ru/s/board/Redmi-NoteXXX/Redmi-Note-9-5G),
[pinned MT6853 defconfig](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/configs/cannon_defconfig#L128-L138),
[connectivity build settings](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/misc/mediatek/connectivity/Makefile#L50-L58),
and [MT6853 ADIE selection](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/misc/mediatek/connectivity/common/common_main/platform/mt6853.c#L27-L28).
The Linux sources are GPL-2.0 hardware references; this port does not copy
their implementation.

## Reusable XNU work

The pinned [Open Mapple common XNU tree](https://github.com/open-mapple/xnu_kernel_mediatek_common/tree/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c)
already contains a substantial MT6631 path:

| Source | Reusable behavior | Cannong-specific boundary |
| --- | --- | --- |
| [`bsd/dev/mt6631_wifi.c`](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/bsd/dev/mt6631_wifi.c) | CONNSYS state inspection and A-die detection; power sequencing; WMT/STP initialization; firmware loading; WFDMA rings; capability queries; basic station setup, scanning, and joining. | The file is compiled only for MT6781 and describes its `SOC2_1X1`/AXI WLAN path. MT6853's `SOC2_2X2` selection and CONNSYS host setup require separate hardware derivation. |
| [`iokit/Kernel/arm/MT6631WiFi.cpp`](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/iokit/Kernel/arm/MT6631WiFi.cpp) | XNU contiguous DMA allocation, cache maintenance, and the MCU-visible EMI window. | Its 5 MiB EMI window, 0x48000 DMA allocation, 32-bit constraints, and memory-hole assumptions are for the realme 8i path. Do not copy its addresses or allocator policy. |
| [`iokit/Kernel/arm/MT6631WLAN.cpp`](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/iokit/Kernel/arm/MT6631WLAN.cpp) | iOS-facing IOKit registry shape and the `en0` interface stand-in. | It does not provide a complete Apple IO80211 stack and is also MT6781-gated. |
| [`iokit/Kernel/arm/MTKPwrap.cpp`](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/iokit/Kernel/arm/MTKPwrap.cpp) | An example of regulator operations serialized through MediaTek PWRAP. | The Wi-Fi rail register table is MT6781/MT6366-specific. Cannong's MT6359 PMIC and board rail configuration must be derived separately. |

The common tree's [NOTICE](https://github.com/open-mapple/xnu_kernel_mediatek_common/blob/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c/NOTICE)
marks its added source files MIT; preserve notices and identify imported files
in the manifest if they are reused. The Linux driver remains a hardware
reference, not a source to copy into the XNU tree.

## Bring-up order

1. Finish the LK memory/ownership report before reserving an EMI pool. CONNSYS
   DMA must not overlap XNU, Android-owned memory, Linux pstore, or a live CMA
   allocation.
2. Derive MT6853 CONNSYS power, clocks, reset, bus protection, EMI remap,
   pinmux, PWRAP rails, WFDMA descriptor format, DMA width, and cache policy
   from the pinned board sources. Keep the runtime gates closed during this
   work.
3. Implement a cannong-specific read-only state capture and verify host/CONNSYS
   state before any write sequence. The existing MT6631 detection path changes
   rails, pinmux, clocks, reset, and power state; it is not a read-only probe.
4. Adapt only the device-independent MT6631 protocol code after confirming
   the populated ADIE and the firmware interface. Keep firmware out of this
   repository and the tracker.
5. Add the network interface and iOS registry metadata after CONNSYS firmware
   and packet transfer are independently working. Keep scan, authentication,
   station join, Bluetooth coexistence, and power management as separate
   verification areas.

The Wi-Fi tracker state stays unknown on cannong: these sources establish a
candidate and a reuse path, not a running XNU driver or a working connection.
