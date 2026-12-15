# Cannong display path

Status: recovery shows the LK-provided framebuffer and identifies the J22 DSI
video-mode panel family. Native XNU has a gated framebuffer console, but there
is no LK-to-XNU capture proving scanout ownership or the active buffer. The
first display target is to retain and draw into LK's scanout; this port does
not need to initialize the DSI panel to print early diagnostics.

## Board evidence

The 2026-12-15 recovery observation decoded the inherited
`/chosen/atag,videolfb` as base `0x7be80000`, allocation size `0x01d80000`,
and panel name `dsi_vdo_j22_43_03_0c_lcm_drv`. Recovery `fb0` reports
`virtual_size=1088,7104`, 32 bpp and a 4352-byte stride. A visible
1080 × 2340 frame at that stride occupies `0x9b6400` bytes; rounded to the
port's 16 KiB mapping granule, it is `0x9b8000`. These values describe
recovery's inherited configuration, not the memory map or scanout at a native
XNU handoff.

The read-only `LCM_name` boot argument and the public cannon device-tree file
list identify a matching `dsi_panel_j22_43_03_0c_vdo_mi.xml` configuration.
That XML is proprietary and was not opened or copied. The pinned public MT6853
Linux tree contains
[`panel_j22_43_03_0c_vdo.c`](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/gpu/drm/panel/panel_j22_43_03_0c_vdo.c),
which identifies compatible `j22_43_03_0c,vdo` and a matching 1080 × 2340
mode. It does not identify the glass manufacturer.

The Linux panel source describes a four-lane RGB888 DSI video link with
sync-pulse mode, low-power packets, EOT and a non-continuous clock. Its default
60 Hz mode uses a 184.507 MHz pixel clock and horizontal/vertical
sync/back/front porches of 18/22/114 and 4/28/120. The source also contains a
panel reset sequence and optional positive/negative 5.4 V display-bias and
LM36273 backlight-bias setup. It is GPL-2.0 and is a hardware reference only;
no Linux panel code is copied into the APSL kernel.

## First XNU console

Open Mapple's existing framebuffer console in
[`pe_serial.c`](../port-references/xnu_kernel_mediatek_common/pexpert/arm/pe_serial.c)
draws kernel text through the `mapple-fbcon` ADT node. The cannong patch
restricts it to the inherited boot-video base, 1080 × 2340 geometry, 32-bit
pixels, a bounded stride, zero offset/rotation, 16 KiB alignment and a single
rounded visible frame. It also requires a loader-supplied
`cannong-scanout-owned=1` assertion. The ADT editor refuses to add this
assertion, and the kernel has no hard-coded physical framebuffer address.

Before opening the console at a native handoff, the loader and sanitized
handoff capture must establish all of the following:

1. The LK video tag and XNU boot arguments agree on dimensions, stride, depth,
   offset and rotation.
2. The tagged range is inside live DRAM and does not overlap any firmware,
   Android, loader, initrd, FDT or XNU allocation.
3. The display engine is actively scanning the same base that XNU will map.
   Do not assume the first buffer is active just because the allocation is
   large enough for multiple frames.
4. The loader owns the framebuffer reservation for the whole XNU session and
   proves the panel remains powered without changing its reset or bias rails.

The report checker requires an explicit active scanout base and verifies that
it agrees with the boot-video tag and the single-frame ADT range. Its digest
check binds the report to a supplied sanitized capture; it does not parse that
capture or prove that the producer included every reservation. Keep raw
captures and all vendor data out of Git and the tracker.

## Bring-up order

1. Keep the existing CPU text console and inherited scanout as the only initial
   display path. Confirm its address and ownership from the actual loader
   handoff before mapping or writing the framebuffer.
2. Capture a boot log showing XNU's console gate rejected or accepted the
   framebuffer for a specific reason. Do not call a lit recovery screen proof
   of native XNU display support.
3. Add a native MT6853 DSI/display driver only if the inherited scanout cannot
   be retained. Derive controller, reset GPIO, regulators, bias IC, clocking,
   and lane timing separately from the GPL Linux reference and verify every
   resource's handoff owner first. Keep panel reset and rail writes disabled
   until then.
4. Treat touch as a separate path. Display success says nothing about the
   FTS8719 touch controller or its interrupt route.

References:

* [Pinned MT6853 panel driver](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/gpu/drm/panel/panel_j22_43_03_0c_vdo.c)
* [Pinned MT6853 framebuffer boot-tag parser](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/misc/mediatek/video/mt6853/videox/mtkfb.c#L2188-L2308)
* [cannon proprietary-file manifest entry](https://github.com/AOSP-on-Cannon/device_xiaomi_cannon/blob/android-12/proprietary-files.txt#L874) (filename only; proprietary XML not inspected)
* [Cannong ADT additions](DEVICE-TREE-PORT.md)
* [LK handoff report format](HANDOFF-REPORT.md)
