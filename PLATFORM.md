# Cannong platform checks · 2026-12-14

## Interrupts

The local recovery observation for MT6853T records PSCI SMC, GICv3 and timer PPIs 13, 14, 11, 10. The third tuple gives the virtual timer INTID 16 + 11 = 27. The reported 13 MHz still needs comparison with CNTFRQ_EL0 at entry. The MT6853 patch shares Open Mapple's CPU configuration and Group 1 IRQ dispatch, selects 27 and rejects a conflicting timer property. It keeps the MT6781 device drivers disabled. The eight-core single scheduler cluster is an upstream assumption. Secondary CPU startup, redistributor stride and interrupt delivery remain untested.

The patch applies to Open Mapple xnu_kernel_mediatek_common revision 9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c. Changes to Apple XNU files follow APSL 2.0. Preserve upstream APPLE_LICENSE, NOTICE and the MIT notices of dipa-studio and other contributors. The patch changes board selection, timer selection and IRQ dispatch. The manifest does not yet select a cannong kernel target.

## Recovery memory

The archived local observation is loader/mapple/boot/evidence.json at 8c6999eadccead3622e1daef5565dfe8afd0ad08 in the former UniXNU-cannong repository. Keep the observation outside this repository. The audit checks the 4 GiB extent, matches 21 fixed reservations by name and range to the 31 recovery allocations, and merges those allocations with seven reported gaps. This snapshot produced 21 disjoint exclusions covering 770129920 bytes. All remaining space is unclassified. Eleven dynamic requests lack final ownership information. The audit is specific to this capture format and cannot approve placement. Exit 1 indicates invalid input, 2 means placement remains blocked.

Before a boot image can use a load window, capture the loader's actual memory and reservation handoff including its stack, heap, payload, device tree and dynamic allocations. Android 15 shell access to /proc/iomem and the live memory property was denied. Do not infer free RAM from the recovery snapshot.

## USB

Read-only Android inspection resolved musb-hdrc to the platform device 11201000.mtu3_0 and its driver mtu3_phone. The diagnostic uses register definitions from drivers/usb/mtu3/mtu3_hw_regs.h at the Linux revision in REFS.md as a hardware reference only. The caller must establish clock and mapping ownership first. The reader ABI takes two unsigned 32-bit arguments (bank, byte offset) and returns a signed 64-bit value, negative on failure. Bank 0 is IPPC and bank 1 is the device MAC. The probe checks power, reset and VBUS before requesting the raw speed field. No callback is installed on hardware. No MMIO or USB packet was sent by this diagnostic.

The next integration needs an MT6853 platform mapping callback, a kernel build target and a transport compatible with the host logger. Validate against an independent early console before relying on USB panic capture. No persistent log writes are enabled.
