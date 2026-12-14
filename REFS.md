# Redmi Note 9T research

The 2026-12-14 Android 15 ADB check reported M2007J22G, cannong, ro.board.platform=mt6853, ro.vendor.mediatek.platform=MT6853, and fts_ts in dumpsys input. ro.soc.model was empty. Verified boot reported orange. A read-only bootloader fastboot query reported `product=cannong`, `unlocked=yes`, `secure=no`, and `is-userspace=no`. `fastboot boot` support remains unconfirmed because no image was loaded. The 108 GiB data volume is consistent with the [128 GB UFS 2.2 variant](https://www.mi.com/global/product/redmi-note-9t/specs/). The retail SoC is Dimensity 800U with six A55 and two A76 cores and Mali-G57 MC3. The recovery memory node spans 4 GiB but contains reservations. Do not treat it as a contiguous free buffer.

The 2026-12-14 read-only recovery ADB check reported `ro.product.model=Redmi Note 9T`, `ro.product.device=cannon`, and an empty `ro.soc.model`. `/proc/meminfo` reported 3,900,840 kB total RAM and `CmaTotal=CmaFree=458,752 kB` (448 MiB). The live DT's `/reserved-memory/zone-movable-cma-memory` requests `size=0x35000000` and `alloc-ranges=<0xc0000000 0x400000000>`, but has no `reg` property. `/proc/iomem` does not label a CMA interval, and recovery exposes neither `/sys/kernel/mm/cma` nor the CMA debugfs directory. This does not reveal the active CMA base, so the proposed high-memory placement remains blocked. The live DT reports PSCI `compatible=arm,psci-1.0`, `method=smc`, and `enable-method=psci` for all eight CPUs. This records the recovery firmware contract; XNU's SMC calls and PSCI CPU_ON remain untested, so secondary startup stays disabled. The recovery boot arguments report `LCM_name=dsi_vdo_j22_43_03_0c_lcm_drv`; the [public device-tree file list](https://github.com/AOSP-on-Cannon/device_xiaomi_cannon/blob/android-12/proprietary-files.txt#L874) includes a matching `dsi_panel_j22_43_03_0c_vdo_mi.xml` configuration, but identifying the panel maker/specification would require its contents.

After the fastboot query, `fastboot reboot recovery` returned `OKAY` and ADB recovery reappeared. No image, erase, or flash command was issued.

## Revision inventory

All GitHub entries below use main unless labelled otherwise. These are references, not bundled sources.
- [open-mapple/manifest](https://github.com/open-mapple/manifest/tree/52602bca8c75bb569e113e365240a60fa6f589e2) — main 52602bca8c75bb569e113e365240a60fa6f589e2
- [open-mapple/xnu_kernel_mediatek_common](https://github.com/open-mapple/xnu_kernel_mediatek_common/tree/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c) — main 9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c
- [open-mapple/xnu_kernel_mediatek_mt6781](https://github.com/open-mapple/xnu_kernel_mediatek_mt6781/tree/801d7681b0d157e2f5751452edc8e76ae2e866ee) — main 801d7681b0d157e2f5751452edc8e76ae2e866ee
- [open-mapple/xnu_device_realme_spaced](https://github.com/open-mapple/xnu_device_realme_spaced/tree/24708959dce68bd823aa645d5a5d2395a887e506) — main 24708959dce68bd823aa645d5a5d2395a887e506
- [open-mapple/mapple_gpu_mali](https://github.com/open-mapple/mapple_gpu_mali/tree/f893fed9bd8ff26daf1a3303e42b96ac29335b8b) — main f893fed9bd8ff26daf1a3303e42b96ac29335b8b
- [akshaynexus/iOSPlus10](https://github.com/akshaynexus/iOSPlus10/tree/146e889430bab755329dde7104cc0fa002f44bfb) — main 146e889430bab755329dde7104cc0fa002f44bfb
- [akshaynexus/OneiOS](https://github.com/akshaynexus/OneiOS/tree/b948ddff02bd72a468ff755ec1b44f428212816e) — main b948ddff02bd72a468ff755ec1b44f428212816e
- Android kernel reference, xiaomi-mt6853-devs/android_kernel_xiaomi_cannon, lineage-20 61923102fe542f96a4a993b78760c975c0b7508f. Review GPL files as hardware references only. Inspect arch/arm64/configs/cannon_defconfig, drivers/gpu/drm/panel/panel_j22_*, drivers/scsi/ufs/mediatek/mt6853/ and sound/soc/mediatek/mt6853/mt6853-mt6359.c.

## Bring-up order and evidence

1. Confirm all memory exclusions, clocks, GICv3 and PSCI on MT6853 before placing an image. The [Narzo 30 Pro](https://hackios.appaiproxy.com/device/realme-narzo-30-pro) matches the SoC. Tracker reports touch, partial boot and broken GPU. No reusable XNU source was listed there.
2. Keep the console visible on the inherited framebuffer. The realme device.conf uses an unrelated touch driver and writable storage. Do not boot those defaults. Identify the active J22 panel before DSI initialization.
3. Build read-only UFS diagnostics, then validate FocalTech input and buttons. No writing logs to userdata. iOSPlus10 patch 0367 assumes its own UFS layout. Patch 0360 needs a panic-safe polling transport. Mapple bsd/dev/usb_link.c targets MT6781 MUSB, whereas cannong uses MTU3. Port the transport before enabling UDP 5140 logging or 5141 control. Neither is operational yet; [docs/USB-DEBUG-PORT.md](docs/USB-DEBUG-PORT.md) records the controller gap and implementation gates.
4. Establish CPU rendering. The [realme 8i](https://hackios.appaiproxy.com/device/realme-8i) reports working Metal, audio, battery, modem and camera. Its G57 MC2 differs from MC3. Compare driver/metal, driver/vmg_air.c, driver/isa, docs/uapi.md and the MappleGPU kernel interface. See also [viva-gpu by Nicola Leone Ciardi - https://github.com/Nik300/viva-gpu](https://github.com/Nik300/viva-gpu). Review GPL-3.0-or-later additional attribution terms and NOTICE before any import. Keep APSL and MIT notices on kernel sources.
5. Check HEVC separately for white snapshots. OneiOS kernel/patches/oneios-hosted/codec and runtime/bridges/encoder depend on Android MediaCodec. Native XNU cannot assume an Android host. Record Metal failures, memory pressure and GPU faults separately.
6. Identify the exact wireless chip and amplifier before adapting Wi-Fi or audio. Test battery, thermal, radio and camera independently. No iOS subsystem has been proven on this phone.

Tracker CLI reviewed 2026-12-14, SHA-256 b8bbadf540c1beeea875c1c20c8d9c6f7fd8af3d1e9877e8c418069bbe785456.

- [open-mapple/mapple_build](https://github.com/open-mapple/mapple_build/tree/33366bc83038e7c2edb37cd669444f9345259cbd) — main 33366bc83038e7c2edb37cd669444f9345259cbd, MIT. The kernel target uses envsetup.sh and core/mka.sh.
- [open-mapple/mapple_loader](https://github.com/open-mapple/mapple_loader/tree/c716e66bb5f742caed897a6b8751cd95e1b1fb00) — main c716e66bb5f742caed897a6b8751cd95e1b1fb00, MIT. Its MT6781 path zero-fills Mach-O segment memory before copying file data; the cannong loader must preserve this kernel BSS contract.
