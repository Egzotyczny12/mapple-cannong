# LK-to-XNU handoff report

`cannongctl handoff-check <report.json>` validates a local `cannong.lk-handoff.v1`
capture. It checks that the claimed physical ranges are internally consistent.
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
| `schema` | `cannong.lk-handoff.v1` |
| `device` | `model_number: M2007J22G`, `codename: cannong`, `soc: MT6853` |
| `capture` | `complete: true`, a non-empty `method`, and the 64-character SHA-256 of the sanitized capture used to prepare the report |
| `memory.dram` | Every live DRAM extent, each as `{name, base, size}` |
| `memory.ownership` | A disjoint, gap-free owner map covering every DRAM byte. Each `{name, role, base, size, evidence}` identifies the observed owner and source. Roles are `firmware`, `reserved`, `android`, `loader`, `initrd`, `fdt`, `xnu`, or `free-to-xnu`; unknown or pending memory is rejected. |
| `memory.dynamic_requests` | Every dynamic reservation request from the handoff, with `{name, resolved, role, base, size}`. Every request must be resolved to a range with a matching ownership entry. |
| `objects` | Physical ranges for `loader.image`, `loader.stack`, `loader.heap`, `initrd`, `fdt`, `xnu.adt`, `xnu.boot_args`, and `xnu.stack`, each with `{name, role, base, size}`. Every object must fit inside a DRAM ownership range with the same role. |
| `kernel_segments` | Each loaded XNU segment as `{name, base, size, executable}`. Segment destinations must be disjoint and owned by XNU. |
| `handoff.lk_entry` | Observed `pc`, `sp`, `x0`, `exception_level`, and `sctlr` on loader entry. PC and SP must fit the captured loader image and stack. |
| `handoff.xnu_entry` | Observed `pc`, `sp`, `x0`, `dtb_pa`, `exception_level`, and `sctlr` at XNU entry. The checker requires EL1 with MMU and data cache disabled. PC must be in an executable segment; SP, x0, and DTB must fit the recorded stack, boot arguments, and FDT. |

Addresses and sizes are unsigned JSON integers. Ranges use `[base, base + size)`.
Stack pointers may equal the top of the recorded stack. The capture must come
from the actual cannong loader path and include every reserved range and dynamic
assignment; a summary that omits an allocator or an owner cannot pass review.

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
cargo run --locked -- handoff-check /path/to/handoff.json
```

A successful check means the report is structurally complete and its listed
ranges agree. A human must still review the loader source and capture provenance
before considering a boot. The command never writes to the phone or chooses a
load address.
