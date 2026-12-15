# Cannong Apple Device Tree additions

`cannongctl adt-add-peripherals BASE.adt OUTPUT.adt` is a host-only editor for
an Apple Device Tree (ADT). It parses and serializes the existing tree through
the MIT `xnuloader::adt::Node` crate from OneiOS, pinned in `Cargo.toml`. It
adds or fills the board properties needed for the staged GPIO, EINT, SPI4 and
FTS IOKit services.

The command requires the expected `device-tree` root, the MT6853 `/arm-io`
translation (`SOC_BASE=0x01000000`), and an existing GIC node with a valid
phandle. Conflicting static properties or duplicate phandles stop the edit.
Compatible strings are merged with existing lists. The APIRQ phandle is
allocated above the highest existing handle when that node does not already
have one.

The added resources follow the pinned MT6853 Linux device tree and the
recovery observations documented in [REFS.md](../REFS.md):

| ADT node | Register range | Interrupt route |
| --- | --- | --- |
| `/arm-io/gpio` | `0x10005000`, 0x1000 bytes | none added |
| `/arm-io/keypad` | `0x10010000`, 0x1000 bytes | GIC SPI 74 → absolute INTID 106, rising edge |
| `/arm-io/apirq` | `0x1000b000`, 0x1000 bytes | GIC SPI 212 → absolute INTID 244, level high |
| `/arm-io/spi4` | `0x11018000`, 0x100 bytes | GIC SPI 163 → absolute INTID 195, level high |
| `/arm-io/fts_ts` | no register mapping | APIRQ/EINT line 14, falling edge |
| `/mapple-fbcon` | `0x7be80000`, one 16 KiB-rounded frame | inherited LK video tag; no interrupt |
| `/mapple-ufs` | `0x11270000`, `0x2300` bytes | none added |
| `/mapple-gpu-state` | topckgen `0x10000000`/`0x1000`, APMIXEDSYS `0x1000c000`/`0xe00`, SPM `0x10006000`/`0x1000`, infracfg `0x1020e000`/`0x1000`, infracfg_pdn `0x10215000`/`0x1000`, MFGCFG `0x13fbf000`/`0x1000` | none added |
| `/arm-io/pwrap` | `0x10026000` and `0x10028000`, 0x1000 bytes each | GIC SPI 220 → absolute INTID 252, level high |
| `/arm-io/pwrap/pmic` | no register mapping | APIRQ/EINT line 118, level high |
| `/arm-io/gpu` | `0x13000000`, `0x4000` bytes | GIC SPIs 364–368 → absolute INTIDs 396–400, level high |

Register addresses are encoded relative to `/arm-io` using the pinned Mapple
ADT convention. The touch node references the APIRQ phandle and carries the
`<14 2>` interrupt specifier. This lets the FTS service look up the touch nub
for its interrupt event source while it remains matched to the GPIO node for
its MMIO mapping.

The framebuffer values are a candidate derived from the recovery's inherited
LK video tag and `fb0` stride. The node records the first visible frame range,
not the full multi-buffer allocation. The command rejects an existing
`cannong-scanout-owned` property and never adds it. XNU's MT6853 console still
requires that grant plus agreement with the boot-video base, geometry, stride,
rotation and offset before mapping scanout. Recovery evidence does not prove
those conditions at a future XNU handoff.

The keypad node maps volume-up and volume-down from the observed matrix bits
0 and 1. It rejects an existing `cannong-keypad-owned` property and never adds
that grant. The command also rejects existing `cannong-fts-gpio-owned` and
`cannong-eint-owned` properties and never adds those grants. It does not choose
kernel memory ranges, set boot arguments, configure GPIO pinmux, verify
firmware or clock state, build XNU, or produce a boot image. Static
Linux/recovery data is not proof that LK handed these peripherals to XNU. The
checked-in synthetic ADT fixture lacks production board details, and the
command has not been run on a production ADT or on the phone.

`/mapple-ufs` follows Mapple's root-level UFS node convention. Its `reg` range
matches the MT6853 state probe's exact aperture. The command rejects an
existing `cannong-ufs-state-owned` property and never adds it. The probe also
requires `mp_ufsprobe=1`; with either gate closed it returns before MMIO
mapping. This ADT entry does not initialize UFS, submit a command, allocate
DMA, or read storage. A loader may add the state-ownership grant only after
confirming LK has stopped using the host and that the UFSHCI register window
is powered and clocked for safe reads.

The pwrap node carries the two MT6853 PMIF windows and its GIC SPI 220
specifier. Its PMIC child references the APIRQ controller at EINT 118, which
is the Linux-described power-key interrupt route. The editor rejects existing
`cannong-pmif-owned` and `cannong-powerkey-owned` properties and never adds
them. The PMIF and power-key services remain disabled until their boot
arguments and grants are supplied by a loader that has established exclusive
ownership; this ADT metadata does not access the PMIC or enable its interrupts.

The Mali node uses the pinned MT6853 register aperture and five Linux-described
GPU interrupts. The editor rejects `cannong-gpu-info-owned` and never adds it.
`CannongMaliInfo` only reads the GPU ID and feature registers when both
`mp_gpu_info=1` and that exact ownership grant are present. The grant must come
from a loader that has separately established exclusive ownership and verified
that the GPU is already powered and clocked. The probe does not power, reset,
configure, or submit work to the GPU.

`/mapple-gpu-state` gives the read-only MFG state probe exact topckgen,
APMIXEDSYS, SPM, infracfg, infracfg_pdn and MFGCFG ranges. The editor rejects
`cannong-gpu-state-owned` and never adds it. `CannongGPUState` additionally
requires `mp_gpu_state=1`, maps the ranges with `VM_PROT_READ`, and records
power-domain status, PLL/mux values, MFG1 bus protection and the MFGCFG gate
state. It performs no register writes. The grant remains unavailable until a
loader has established safe handoff access to all six regions.

Keep any base ADT and generated output outside version control; do not include
personal identifiers or vendor blobs. A real loader still needs a captured LK
handoff and independent resource ownership checks before it can create a
bootable ADT or open any driver gate.
