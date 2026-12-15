# First boot debugging

Status as of 2026-12-15: there is no bootable cannong image and no XNU boot on
the phone. The existing XNU stage trace is volatile kernel memory and is
replayed only after serial initialization. Its serial path has not been
verified on cannong, so the trace alone is not enough to diagnose an early
hang or panic.

## Current milestone

A Linux-built ARM64 development-kernel executable is recorded in
[`BUILD.md`](../BUILD.md), from the QMU-ring source revision
`425abfb9b69b8c18cf2a0365a1c8af8b386d09f9`. The current source is newer: the
Mali identity probe now maps its registers read-only, and that change has not
been rebuilt. The artifact is a kernel executable only; there is no cannong
loader, validated live LK handoff/map, configured MTU3 console gadget, iOS
root, or bootable phone image. No XNU phone boot has been attempted.

## Existing host command

`cannongctl` is the single host entry point. In native mode it delegates boot
log and control requests to `op10tool`; live logging delegates to iOSPlus10's
`scripts/debug/usblog.sh`. Hosted mode delegates log capture to
`oneios-tool phone log`, and panic symbolization to `oneios-tool sym kernel`.
The host tools handle their existing protocols and formats; this repository
does not duplicate those implementations.

The hosted reference is specifically for XNU running as a process under
Android. At the pinned OneiOS revision, `xnuhost` collects the guest console,
host diagnostics and session events into its session log; `oneios-tool phone
log --follow` streams the live log, `phone log --file xnuhost` reads it back,
and `oneios-tool sym kernel` symbolizes captured kernel panics. The
`oneios-hosted` patch README documents first-start, blocked-thread and log
persistence diagnostics, while `docs/booter.md` describes the host/guest log
flow. Cannong's selected Open Mapple path is native XNU, so those Android-host
kernel patches do not belong in its first image. The hosted commands remain
available through `cannongctl --boot hosted` for a future hosted variant.
The reviewed sources are the pinned OneiOS [tool guide](https://github.com/akshaynexus/OneiOS/blob/b948ddff02bd72a468ff755ec1b44f428212816e/tools/oneios-tool/README.md), [`oneios-hosted` patch README](https://github.com/akshaynexus/OneiOS/blob/b948ddff02bd72a468ff755ec1b44f428212816e/kernel/patches/oneios-hosted/README.md), and [booter log-flow notes](https://github.com/akshaynexus/OneiOS/blob/b948ddff02bd72a468ff755ec1b44f428212816e/docs/booter.md).

Install the exact revisions listed in [REFS.md](../REFS.md). Live native
logging also needs `IOSPLUS10_ROOT` set to an absolute path of that checkout.
The host script configures the USB network interface at `192.168.7.1`, writes
UDP 5140 console lines to a host log, and can send time and keepalive packets.
The phone side of the reference protocol uses `192.168.7.2`, UDP 5140 for the
console, and UDP 5141 for control.

## Reference implementation review

The reviewed iOSPlus10 files are from commit
[`146e889430bab755329dde7104cc0fa002f44bfb`](https://github.com/akshaynexus/iOSPlus10/tree/146e889430bab755329dde7104cc0fa002f44bfb),
which matches the pinned repository revision in `REFS.md`.

| Reference | What it provides | SHA-256 of reviewed raw file |
|---|---|---|
| [README-bootlog.md](https://github.com/akshaynexus/iOSPlus10/blob/146e889430bab755329dde7104cc0fa002f44bfb/patches/xnu/README-bootlog.md) | NEGRONI per-boot disk log design and write policy | `db29b4fc739b665240ab02a365262e116e40c2243d9abb96dd6443d902418d1b` |
| [0367-negroni-bootlog.patch](https://github.com/akshaynexus/iOSPlus10/blob/146e889430bab755329dde7104cc0fa002f44bfb/patches/xnu/0367-negroni-bootlog.patch) | UFS-backed log slots and panic writes | `a0b674642daeb559d84a6c7a3f2f8e5cd79b66617f5515f0093f5ed5d0eb0fa6` |
| [README-panic.md](https://github.com/akshaynexus/iOSPlus10/blob/146e889430bab755329dde7104cc0fa002f44bfb/patches/xnu/README-panic.md) | panic hold loop and USB behavior | `849197213715309f11adc520c1b0a00fcd81bb925c4588e133ac767cb0f6669b` |
| [0360-negroni-panic-usb.patch](https://github.com/akshaynexus/iOSPlus10/blob/146e889430bab755329dde7104cc0fa002f44bfb/patches/xnu/0360-negroni-panic-usb.patch) | polled panic-time USB logging and control | `353b880d2b1a3250415049f5c98357d7d7dd627adc32a192147da81ab1735c49` |
| [README-usb.md](https://github.com/akshaynexus/iOSPlus10/blob/146e889430bab755329dde7104cc0fa002f44bfb/patches/xnu/README-usb.md) | DWC3 gadget, endpoint, DMA, and reconnect notes | `8bafd25991a3b90867c4f22e799011a34489d9ed6e9650822db0cd7140ecc571` |
| [usb-network.md](https://github.com/akshaynexus/iOSPlus10/blob/146e889430bab755329dde7104cc0fa002f44bfb/docs/usb-network.md) | host-side USB Ethernet setup | `a391309289f7b8bbadfad2467e2aa7864bdb5213463bc415e58fa26553f376dd` |
| [usblog.sh](https://github.com/akshaynexus/iOSPlus10/blob/146e889430bab755329dde7104cc0fa002f44bfb/scripts/debug/usblog.sh) | host interface watcher and UDP log capture | `c6f177f3394cb5f007189d16c2d5fdd282b67f10d15544991e4001fdb3d21e9a` |

The host protocol and its operating rules can be reused. The kernel driver in
0360 is a NEGRONI DWC3 implementation: it polls DWC3 events and endpoints in a
panic loop, sends the console over CDC-ECM, and avoids locks, allocations,
sleeps, and the normal network stack. Cannong's controller is MediaTek MTU3.
This port needs an MTU3/QMU backend before that panic strategy can carry logs.

The 0367 patch writes a 36 MiB area in NEGRONI's UFS userdata on every boot by
default. Its layout anchor, block offsets, HFS+ root, and UFS writer belong to
that port. Cannong has no validated XNU userdata logging path or corresponding
area layout. Do not apply 0367 or enable writes to phone storage for bring-up.

## Open Mapple loader boundary

The pinned [Mapple loader](https://github.com/open-mapple/mapple_loader/tree/c716e66bb5f742caed897a6b8751cd95e1b1fb00)
is an MT6781/realme 8i implementation. Its optional `PASS_THROUGH` branch calls
`plog_reset()` before chaining the Android image
([branch](https://github.com/open-mapple/mapple_loader/blob/c716e66bb5f742caed897a6b8751cd95e1b1fb00/mtk/loader/mtkloader.c#L3931-L3940)).
That routine writes the ramoops header at `0x4d09f000`
([definitions and reset](https://github.com/open-mapple/mapple_loader/blob/c716e66bb5f742caed897a6b8751cd95e1b1fb00/mtk/loader/mtkdbg.h#L21-L27),
[header writes](https://github.com/open-mapple/mapple_loader/blob/c716e66bb5f742caed897a6b8751cd95e1b1fb00/mtk/loader/mtkdbg.h#L125-L130)).
Cannong recovery currently reserves the full containing range
`[0x4d010000, 0x4d0f0000)` for Linux pstore. Do not build or boot that branch
unchanged.

The same loader copies its chain stub to `0x4a000000` and enters Android at
`0x40080000` ([addresses](https://github.com/open-mapple/mapple_loader/blob/c716e66bb5f742caed897a6b8751cd95e1b1fb00/mtk/loader/mtkloader.c#L283-L285),
[copy and jump](https://github.com/open-mapple/mapple_loader/blob/c716e66bb5f742caed897a6b8751cd95e1b1fb00/mtk/loader/mtkloader.c#L1032-L1042)).
Those DRAM placements have no cannong LK ownership evidence. The existing
handoff checker still has no live LK report; the recovery memory snapshot is
not a substitute.

## Cannong first-image gates

1. Capture and validate a complete LK-to-XNU handoff report before selecting
   loader, stack, payload, FDT, or kernel addresses. Keep the report checker
   fail-closed and use only values captured from the target handoff.
2. Build a cannong loader path that does not reset or write Linux-owned
   ramoops. Establish loader and peripheral ownership before enabling MMIO,
   DMA, the framebuffer, or storage access.
3. Complete the MTU3 device path: exclusive controller and PHY ownership,
   clock/power and VBUS state, EP0 control, CDC-ECM endpoints, QMU ownership,
   cache synchronization, Ethernet framing, and the UDP 5140/5141 protocol.
   The existing `src/mtu3.rs` and `src/usb.rs` contain gated pieces, not a
   configured gadget. See [USB-DEBUG-PORT.md](USB-DEBUG-PORT.md).
4. Route the early XNU trace and panic log through the MTU3 transport. Keep
   panic handling polled and bounded, with no locks, allocation, or sleeps.
   Retain the volatile trace as an additional source; it is not a persistent
   log.
5. Before any phone boot, prepare the host capture with
   `cannongctl log --follow`. No image has been booted on this phone. A boot or
   storage write remains a separate phone operation; ask before any action
   that flashes or wipes it.

Until these gates are met, the port has build-time diagnostics but no usable
first-boot log channel. No tracker boot-status claim is supported yet.
