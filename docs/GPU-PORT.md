# Mali-G57 MC3 port notes

Research checked 2026-12-15. The target is Redmi Note 9T M2007J22G,
MT6853/Dimensity 800U, with Mali-G57 MC3 (Valhall v9, job manager). The
tracker entry for this phone has no GPU result. The phone is not currently
attached to ADB, so these notes use the pinned board sources and public tracker
references rather than a new device observation.

## Closest port evidence

| Device | GPU and result | Reuse value |
| --- | --- | --- |
| [realme Narzo 30 Pro](https://hackios.appaiproxy.com/device/realme-narzo-30-pro) | Same MT6853 and Mali-G57 MC3. The tracker records GPU acceleration as broken, citing a porter report that it is not available yet. [Source post](https://www.reddit.com/r/hackios/comments/1xlq4qr/realme_narzo_30_pro_ios_16716_port). | Best warning for the exact SoC and core count; no reusable XNU GPU driver is listed. |
| [Redmi Note 11 Pro 4G](https://hackios.appaiproxy.com/device/redmi-note-11-pro) | Mali-G57 MC2 on MT6781. `Nik300/viva-gpu` reports native Metal drawing the full iOS UI; its November 2026 notes measure about 37 fps on the heaviest home-screen animation. Its separate XNU job-manager driver is in `Nik300/ios-viva`, branch `viva`. | Best same-G57 Valhall job-manager and native iOS Metal reference. Core count and MTK board differ; the GPL-3.0-or-later userspace repo adds a section 7(b) attribution term, so use it as design reference unless each intended file's licensing is cleared. |
| [realme 8i](https://hackios.appaiproxy.com/device/realme-8i) | Mali-G57 MC2. Open Mapple's native Metal stack is Metal → `mapple_gpu_mali` AIR/NIR or Valhall compiler → Mesa Panfrost → `libdrm-xnu` → `MappleGPU`. The tracker has no measured FPS; the maintainer reports a slow UI. Release notes warn that heavy wallpapers can run out of GPU memory. | Closest Open Mapple code and same Valhall v9 job-manager generation, but MT6781 and MC2 power/clocks differ. |
| [Galaxy A22 5G](https://hackios.appaiproxy.com/device/a22-5g) | Mali-G57 MC2. HakiOS reports Mesa Panfrost GLES at about 43–52 FPS in normal use, with peaks near 58–59; its README says CPU work in the framebuffer path is the limit. [Pinned README](https://github.com/nicolascuaces/hakios-xnu-kernel/blob/3d30c12355609cbf28131966371d26f7f65891d7/README.md). | The `redwood_mali_a22.h` bring-up documents a second G57 v9 job-manager implementation and MT6359 PMIF sequencing, but its MT6833 Samsung clocks and four MFG domains are board-specific. |

The tracker currently associates all three G57 variants with Mesa Panfrost. Its
per-area records distinguish Open Mapple Metal from the A22 GLES result; those
results do not prove MC3 support on cannong.

`viva-gpu` is the strongest same-GPU software reference found so far. Its
Metal plug-in offers two shader paths (AIR → NIR → Panfrost, or AIR → Valhall
machine code), while `ios-viva` supplies a native XNU job-manager driver and
the kernel/userspace contract. The upstream reports full UI rendering on the
MC2 phone, but also documents missing Metal features and GPU faults that can
blank an app. Its per-process and global memory limits and fault isolation are
useful design references. Do not copy its board power, clock, MMU or memory
settings onto MT6853: the Redmi Note 9T has MC3 on a different SoC and its
MFG/PLL/power path is not interchangeable. `mapple_gpu_mali` is Open Mapple's
GPL-3.0-or-later-derived implementation of this stack; its XNU and userspace
files need individual license review before reuse in this tree. The reviewed
source points are [`Nik300/viva-gpu` at `4f78365`](https://github.com/Nik300/viva-gpu/tree/4f7836533c286c76c003c371dee40e87e6daa345)
and [`Nik300/ios-viva` branch `viva`, patch `0100`](https://github.com/Nik300/ios-viva/blob/c92006876896defce18ce5a22868e432aec6ebe1/xnu/patches/0100-viva-gpu-mali.patch).

## New same-GPU Android PanVK references

Current Android projects also run PanVK through the vendor `mali_kbase`
interface on G57. `zenithblue-oss/panvk-kbase-android` lists G57/G78 in its
Valhall v9 Job Manager profile, while `JimVulkan/mali-panvk` reports tests on
Galaxy A15 and Tab A11 with Mali-G57 MC2 / MediaTek Helio G99 (MT6789). Both
use Android's `/dev/mali0` kbase backend. They are useful for G57 Job Manager,
feature, fault and memory-pressure research, but are not native XNU kernel
drivers and do not replace the Open Mapple XNU-to-Panfrost path. Cannong's
native port has no kbase kernel service, and the tracker records no hosted
OneiOS mode for this project.

The newer `HaziqDanish211/ZyqDriversMali` migration explicitly says its
current build has not been compiled or tested on a physical G57 device; do
not treat it as working-device evidence. These Android repositories are
research references only, and no code from them is copied. The PanVK-kbase
project labels its build/patch/test scaffolding MIT, retains Mesa's per-file
licenses, and includes Arm kbase UAPI headers under GPL-2.0 WITH the
Linux-syscall note; review those separately before any future reuse.

## Cannong hardware differences

The pinned Xiaomi MT6853 device tree describes Mali at `0x13000000`, five
interrupts (GPU, MMU, JOB, EVENT and PWR), MFGCFG at `0x13fbf000`, MFGPLL and
MFG reference clocks, and power domains MFG0/1/2/3/5. It names VPROC1 and
VSRAM_MD as GPU supplies. The local Android kernel checkout is partial and
does not contain `drivers/gpu` or `drivers/misc/mediatek`; its device tree is
the available board-specific source here. [Pinned MT6853 DTS](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts#L3091-L3135).

## MT6853 power and clock sequence

The pinned MT6853 Linux gpufreq and clock sources establish the board's
dependencies and sequencing. They are GPL-2.0 hardware references only; this
summary does not authorize copying their implementation into the APSL XNU
tree.

- The device tree binds VSRAM_GPU to VSRAM_MD and VGPU to VPROC1. Linux enables
  VSRAM before VGPU, then enables MFG domains, then sets the BG3D gate and
  configures the MFG asynchronous and Q-channel clock controls. Shutdown
  reverses the main order: gate, domains, VGPU, then VSRAM. This describes the
  Android driver's path, not a proven-safe XNU sequence or the state LK leaves
  behind. [MT6853 gpufreq clock controls](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/misc/mediatek/base/power/gpufreq_v1/mt6853/mtk_gpufreq_plat.c#L686-L813), [power order](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/misc/mediatek/base/power/gpufreq_v1/mt6853/mtk_gpufreq_plat.c#L957-L1047), [board bindings](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts#L3108-L3132).
- MFG0 and MFG1 are brought up first. MFG2, MFG3 and MFG5 correspond to shader stacks 0, 2 and 4 and are enabled only when the hardware present mask says those stacks exist; power-down reverses that order. Each clock-framework domain also has separate prepare/unprepare and enable/disable operations, so its SRAM/bus handshakes are part of the domain transition. [Domain ordering](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/misc/mediatek/base/power/gpufreq_v1/mt6853/mtk_gpufreq_plat.c#L744-L785), [domain callbacks](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/clk/mediatek/clk-mt6853-pg.c#L3696-L3814).
- MFG0 has an SRAM power-down/acknowledgement handshake. MFG1 adds `way_en`, four TOPAXI protection stages with status acknowledgements, and its own SRAM handshake. The MFG0/1 power controls use SPM offsets `0x308`/`0x30c`; MFG2/3/5 use `0x310`/`0x314`/`0x31c`. Power-on waits for both `PWR_STATUS` mirrors before releasing clock disable, isolation and reset. Power-off isolates, disables clocks, asserts reset, clears both power bits and waits for both status mirrors to clear. The Linux code contains unbounded polling loops; any XNU implementation must use bounded waits, report the failed stage, and leave the GPU disabled on timeout. [MT6853 MFG0/1 transitions](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/clk/mediatek/clk-mt6853-pg.c#L1209-L1517), [SPM register offsets](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/clk/mediatek/clk-mt6853-pg.c#L135-L153), [MFG2 transition](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/clk/mediatek/clk-mt6853-pg.c#L1519-L1624).
- APMIXEDSYS is at `0x1000c000`; MT6853 MFGPLL CON0/base is offset `0x268`, CON1 is `0x26c`, and its power control is `0x274`. Linux changes frequency by switching the mux to the sub-clock source, writing PCW/POSDIV in CON1, waiting 20 microseconds, then switching back to the main clock. The source also has a frequency-hopping path, so the exact active transition depends on that configuration. These offsets differ from the MT6781 path; do not transplant Mapple's PLL constants or select an operating point from the Linux table without a measured board voltage/clock baseline. [MT6853 APMIXEDSYS node](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts#L827-L831), [MT6853 MFGPLL layout](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/clk/mediatek/clk-mt6853.c#L2314-L2320), [frequency switch](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/misc/mediatek/base/power/gpufreq_v1/mt6853/mtk_gpufreq_plat.c#L2488-L2584).
- The MFG source selector is in topckgen `CLK_CFG_4` at offset `0x50`, bit 18; the MFG reference selector shares the register at bits 16–17. The state probe records this word without changing either selector. The topckgen block is at `0x10000000` in the board tree. [Selector fields](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/clk/mediatek/clk-mt6853.c#L41-L58), [MFG selector definitions](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/clk/mediatek/clk-mt6853.c#L1183-L1192), [topckgen node](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/arch/arm64/boot/dts/mediatek/mt6853.dts#L628-L633).
- MFGCFG's BG3D gate is at `0x13fbf000`: status at offset `0`, set at `+0x4`, clear at `+0x8`, bit 0, parented by `mfg_ref_ck`. This is a gate definition, not proof the register can be accessed by XNU at handoff. [MFGCFG gate](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/clk/mediatek/clk-mt6853-mfgcfg.c#L28-L51).

Patch `0019-mt6853-gpu-state.patch` stages a read-only inventory of the MFG
power-domain status, clock mux, MFGPLL, bus-protection and MFGCFG gate state.
It requires `mp_gpu_state=1` and an exact `cannong-gpu-state-owned=1` grant on
`/mapple-gpu-state`; the ADT editor adds the register ranges but refuses to
create that grant. The probe maps all six regions read-only and writes no
registers. It does not measure VGPU/VSRAM voltage or query GPU shader-present
registers; the separate Mali info probe covers the latter.

No current loader establishes the memory map or supplies this grant, so the
state probe remains inactive, unbuilt and unrun. First establish safe MMIO
access through a reviewed handoff. Keep GPU power sequencing disabled until
the captured state and rail requirements have been independently reviewed.
No GPU power sequencing has been implemented or verified on cannong.

Open Mapple's `MappleGPU.cpp` is wrapped in `#if defined(MT6781)` and documents
the MT6781 PMIC, PLL and four-domain sequence. It is a useful reference for
the Mali job-manager and XNU user-client design, but it cannot be enabled on
MT6853 by changing the match string. Cannong needs its own validated clock,
PMIC, power-domain, interrupt and coherency setup. Keep the existing GPU path
off by default. Do not set an ownership grant or boot argument from Android
observations alone.

Mesa's current [Panfrost support table](https://docs.mesa3d.org/drivers/panfrost.html)
identifies G57 as Valhall v9 with OpenGL ES 3.1 support and no upstream Vulkan
entry for that generation. The community PanVK-kbase projects add an Android
userspace Vulkan path on `/dev/mali0`, but do not provide the native XNU kernel
backend this port needs. The first native Metal target should follow Open
Mapple's direct AIR-to-NIR/Valhall path; do not assume that the Android kbase
Vulkan path can be reused by native XNU.

## Reuse and licenses

- `open-mapple/mapple_gpu_mali`, main at
  [`f893fed9bd8ff26daf1a3303e42b96ac29335b8b`](https://github.com/open-mapple/mapple_gpu_mali/tree/f893fed9bd8ff26daf1a3303e42b96ac29335b8b):
  GPL-3.0-or-later with an additional GPL section 7(b) attribution and NOTICE
  requirements for `viva-gpu`. Its shared GPU UAPI header is MIT, but the
  front-end/compiler sources are not available to mix into APSL code without
  a license review. Preserve the attribution if this project later distributes
  covered code.
- `open-mapple/xnu_kernel_mediatek_common`, main at
  [`9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c`](https://github.com/open-mapple/xnu_kernel_mediatek_common/tree/9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c):
  its XNU-side `MappleGPU` driver and UAPI are the starting design. Preserve
  the repository's APSL and MIT notices; keep MT6781-specific power code out
  of the cannong port until each piece is re-derived.
- `nicolascuaces/hakios-xnu-kernel`, branch `a22-5g` at
  [`3d30c12355609cbf28131966371d26f7f65891d7`](https://github.com/nicolascuaces/hakios-xnu-kernel/tree/3d30c12355609cbf28131966371d26f7f65891d7):
  its README declares the XNU patch APSL and other files MIT, subject to their
  headers. `redwood_mali_a22.h` is a hardware reference only; do not copy its
  MT6833 register or voltage sequence.
- Mesa Panfrost and the Linux Panfrost kernel driver are hardware/software
  references. Review and retain their individual licenses before any reuse;
  no Linux driver code is copied into this APSL kernel.

## Bring-up sequence

1. Keep CPU rendering and the inherited framebuffer as the first display path.
   No GPU MMIO, clock, rail or reset writes are allowed while memory and device
   ownership at LK handoff remain unknown.
2. A gated read-only ID/features capture is staged in
   `patches/0018-mt6853-mali-info.patch`. It validates the `0x13000000/0x4000`
   mapping and logs the architected GPU ID, feature and present-mask registers.
   Both `mp_gpu_info=1` and an exact `cannong-gpu-info-owned=1` device property
   are required before mapping. The current loader supplies neither grant; a
   future loader must prove exclusive ownership and that the GPU is already
   powered and clocked. The probe does not touch IRQs or write GPU registers.
   Record a measured result only after a public boot log exists.
3. Implement a cannong-specific power/clock layer from MT6853 board sources;
   validate each rail, MFG0/1/2/3/5 domain, PLL transition and IRQ before
   enabling job submission. Keep the default boot path GPU-off.
4. Adapt the XNU job-manager service and Panfrost UAPI for the MC3, then bring
   up Panfrost Valhall v9 GLES. Exercise fault recovery and memory limits before
   connecting the native Metal frontend.
5. Add the Metal AIR/NIR/Valhall path only after GLES jobs, cache maintenance,
   IOSurface sharing, interrupt completion and scanout are verified. Test heavy
   wallpapers separately; keep CPU snapshots/widgets until the GPU covers their
   required formats and materials.

No GPU result is established on the Redmi Note 9T. The source probe is
unbuilt and unrun; a build or host-only shader compile does not change the
tracker status.

## Failure triage from other ports

These are cross-device reports for diagnosis, not cannong observations. Keep
the rendering and media paths separate when recording a failure.

| Symptom | Evidence to inspect first | Reference and lesson |
| --- | --- | --- |
| White widget or snapshot | iOS `CMPhotoCompressionSessionAddImage` errors for `hvc1`/`-12900`, VideoToolbox tile messages, and encoder session/frame counters. | The tracker marks the OneiOS white-widget report fixed after publishing Apple's `AppleVideoToolboxParavirtualizationDriver` and routing HEVC through Android `MediaCodec`, including iOS 27's `ests/epti/etil/ecti` tile protocol. Its pinned README reports a boot where `encode-fail` reached zero and the owner saw widgets render, while also noting that the counters showed no frame encoded in that boot. See [the issue source](https://github.com/akshaynexus/OneiOS/blob/b948ddff02bd72a468ff755ec1b44f428212816e/kernel/patches/oneios-hosted/codec/README.md) and [the Rust encoder bridge](https://github.com/akshaynexus/OneiOS/tree/b948ddff02bd72a468ff755ec1b44f428212816e/runtime/bridges/encoder). This is a hosted Android path; a native cannong boot has no Android `MediaCodec` backend, so this is not directly reusable without a separate host bridge. |
| White or black material, widget, or UI surface | Capture Metal and EAGL refusal logs, requested pixel formats, texture/IOSurface IDs, and which process draws the surface. | Tracker reports show distinct causes: an unsupported `RGB8_444_2P` Metal format on the Poco X3 Pro ([source](https://github.com/Jagaimozito/ios-vayu/commit/eefa39a)); a WebKit GPU process that creates a surface but never requests Metal on the Poco F5 Pro ([source](https://github.com/xNekom/ios-mondrian/blob/b77d4d89692cbef884edcd1a8ebbd5de1feabaca/docs/MONDIAN_PORT.md)); and a separate CoreAnimation vibrancy hook failure on an S21 Ultra ([source](https://github.com/rguisantos/S21-baremetal/blob/64e1ad4e63bcfb2b4b146c085fa4fe42c7d3677b/docs/references/tracker-s21u-20261203-vibrancy.md)). Keep CPU snapshots/widgets until the GPU path supports the formats and effects they need. |
| Present stalls or GPU hangs | Preserve pre/post-present timestamps, fault status, fence state, recovery count, and compositor stacks. | A tracker report from Xperia Z5 records four recovered hangs and a slow present, but no captured stacks to localize the cause ([source](https://github.com/MatveyGatiki/ios-sumire/blob/1edb55f/STATE.md)). Recovery makes the system diagnosable; it does not by itself identify or fix the fault. |
| OOM under wallpapers | Record available memory, allocation size, GPU mappings, and the surface/shader active at failure. | The tracker has no separate out-of-memory issue entries. Open Mapple's realme 8i release notes warn that heavy wallpapers may exhaust GPU memory on that older 4 GB phone ([tracker source](https://www.reddit.com/r/hackios/comments/1y1vycq/open_mapple_ios_18710_on_mediatek_getting_closer)). This is a cross-device warning, not a cannong measurement. |

When cannong boots produce any of these symptoms, keep the exact logs or a
pushed report and then add the device issue with that public source. Do not
infer a GPU failure from a white HEIC snapshot, or infer a codec fix from a
GPU-rendered frame.
