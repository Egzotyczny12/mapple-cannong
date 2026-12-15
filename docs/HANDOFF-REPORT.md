# LK-to-XNU handoff report

`cannongctl handoff-check <report.json> --capture <sanitized-capture>` validates
a local `cannong.lk-handoff.v2` report and recomputes the SHA-256 of the supplied
sanitized capture. It checks that the claimed physical ranges are internally
consistent.
It does not prove that the capture came from the attached phone, prove that a
memory owner will release its pages, choose an address, or authorize a boot.

No live LK handoff report exists yet. The recovery `/proc/iomem`, DT and CMA
observations are not substitutes: they describe the recovery kernel and do not
show the memory ownership at the loader-to-XNU transfer. Do not fabricate a
passing report from the recovery snapshot.

## Required report fields

The checker rejects missing fields and incomplete or conflicting ranges.

| Field | Required contents |
| --- | --- |
| `schema` | `cannong.lk-handoff.v2` |
| `device` | `model_number: M2007J22G`, `codename: cannong`, `soc: MT6853` |
| `capture` | `complete: true`, a non-empty `method`, and the 64-character SHA-256 of the sanitized capture supplied to `--capture` |
| `memory.dram` | Every live DRAM extent, each as `{name, base, size}` |
| `memory.ownership` | A disjoint, gap-free owner map covering every DRAM byte. Each `{name, role, base, size, evidence}` identifies the observed owner and source. Roles are `firmware`, `reserved`, `android`, `loader`, `initrd`, `fdt`, `xnu`, or `free-to-xnu`; unknown or pending memory is rejected. |
| `memory.dynamic_requests` | Every dynamic reservation request from the handoff, with `{name, resolved, role, base, size}`. Every request must be resolved to a range with a matching ownership entry. |
| `objects` | Physical ranges for `loader.image`, `loader.stack`, `loader.heap`, `initrd`, `fdt`, `xnu.adt`, `xnu.boot_args`, `xnu.stack`, and `display.framebuffer`, each with `{name, role, base, size}`. Every object must fit inside a DRAM ownership range with the same role. Loader image, stack and heap must be disjoint; all XNU-side objects (`xnu.adt`, `xnu.boot_args`, `xnu.stack`, and the display framebuffer) must be disjoint from one another and from every kernel segment. |
| `display` | `{evidence, active_scanout_base, boot_video}`. `boot_video` records the LK video tag's `{base, width, height, stride, depth, offset, rotation}`. The checker requires a 1080 × 2340, 32-bit frame, zero offset/rotation, a stride from `width * 4` through 8192, and an exact 16 KiB-rounded single-frame range. The ADT framebuffer base, LK video base, and captured active scanout base must agree. |
| `kernel_segments` | Each loaded XNU segment as `{name, base, size, executable}`. Segment destinations must be disjoint and owned by XNU. |
| `handoff.lk_entry` | Observed `pc`, `sp`, `x0`, `exception_level`, and `sctlr` on loader entry. PC and SP must fit the captured loader image and stack; PC must be 4-byte aligned and SP 16-byte aligned. |
| `handoff.xnu_entry` | Observed `pc`, `sp`, `x0`, `dtb_pa`, `exception_level`, and `sctlr` at XNU entry. The checker requires EL1 with MMU and data cache disabled. PC must be in an executable segment, PC must be 4-byte aligned, SP 16-byte aligned, x0 must equal the recorded boot-args base, and dtb_pa must equal the recorded FDT base. |

The XNU argument check follows the pinned Mapple loader's
[`jump_to_kernel` entry ABI](https://github.com/open-mapple/mapple_loader/blob/c716e66bb5f742caed897a6b8751cd95e1b1fb00/mtk/loader/start.S#L58-L82).
The cannong loader must implement and capture the same XNU entry contract.

Addresses and sizes are unsigned JSON integers. Ranges use `[base, base + size)`.
Stack pointers may equal the top of the recorded stack. The capture must come
from the actual cannong loader path and include every reserved range and dynamic
assignment; it must also capture the active display scanout address. A summary
that omits an allocator, owner, or scanout address cannot pass review.

`handoff-check` opens only the sanitized file supplied with `--capture` and
checks that its SHA-256 matches `capture.sha256`. It does not interpret that
file, parse the FDT, or enumerate LK allocator records. In particular, it
cannot detect an omitted dynamic request when the producer sets
`capture.complete` to true. The report producer and reviewer must compare the
dynamic request list and digest against the sanitized capture itself. The
checker still rejects gaps in the ownership partition and any listed
unresolved request.

## Producing a capture

The cannong loader still needs a reviewed MT6853 LK entry path and an early
console before it can emit this report. Capture the loader image, stack and
heap; all LK/firmware and Android reservations; every resolved dynamic request;
the payload and its destinations; the device tree; boot arguments; and both
entry register states. Preserve the raw capture locally and keep vendor data,
personal data, and credentials out of Git and the tracker. Produce a sanitized
report with only the fields above.

Run the checker locally:

```sh
cargo run --locked -- handoff-check /path/to/handoff.json --capture /path/to/sanitized-capture.json
```

A successful check means the supplied capture matches the report's recorded
digest, and the report is structurally consistent with its listed ranges,
including the framebuffer's agreement with the LK video tag and
the display engine's active scanout address. A human must still review the
loader source and capture provenance before considering a boot. The command
never writes to the phone, sets the scanout ownership property, or chooses a
load address.
