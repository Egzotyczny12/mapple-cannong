# Cannong kernel environments

Both builds select DEVELOPMENT, ARM64 and MT6853. The compiler targets plain ARM64. The macOS profile follows Open Mapple's kernel configuration. It does not establish an iOS userspace ABI or a working boot chain.

## macOS

The manual **Cannong kernel** workflow uses a standard macos-15-intel runner, Xcode 16.4 and a SHA-256 pinned KDK 13.5 (22G74). It checks the package signature before installation on the ephemeral runner. The upstream variable XCODE15_DEVELOPER_DIR is retained for compatibility. The job checks the kernel architecture and console symbols. It publishes no vendor data or binary artifacts.

On a Mac with Xcode 16.4 installed, use the reference layout in README.md and set DEVELOPER_DIR and XCODE15_DEVELOPER_DIR to the same Xcode Contents/Developer directory. Set KDKROOT to the installed 22G74 KDK. Run `make kernel`. Output goes to `out/cannong-kernel` only after verification.

## Linux cross-build

Use a dedicated user-writable workspace with no spaces in its absolute path. It defaults to `~/.local/share/iosonand/linux`. Set CANNONG_LINUX_WORK to choose a separate tree for another patch series. The script keeps all compilers, sources, headers and binaries there. A changed source tree can invalidate incremental results. Use a fresh workspace for a different source revision.

The host needs Bash, Git, Make, Clang and LLVM tools, CMake, Ninja, GNU m4, GNU awk, Flex, Bison, Autoconf, Automake, pkg-config, Perl, Python 3, rsync, pax and development headers for ncurses, UUID, libxml2 and zlib. The first run downloads pinned public repositories and builds the host toolchain. The build reuses upstream development scripts including their Python tools. No Python runs on the phone.

Run from the root of this fork. Redirect verbose kernel diagnostics to a local log.

```sh
make linux-prepare
make linux-headers
make linux-build > linux-build.log 2>&1
make linux-check
```

The check inspects ARM64 object format, definitions and references in the actual kernel build for timer IRQ dispatch, framebuffer validation and early console replay. It can run before the link. Inspect the build exit code separately. The Linux compiler shim uses an iPhoneOS SDK selector for cross-compilation, with an explicit arm64-apple-macos13.5 target and XNU_TARGET_OS_OSX matching the machine profile. The SDK directory contains locally built headers.

## Source and compatibility notes

- The [Linux toolchain](https://github.com/Allenwdk/xnu-linux-toolchain/tree/961412e84745aa1a4c9a8183b583cbb6c7c95ba5) supplies the host compatibility files, MIG, IIG, linker wrappers, XNU patches and Firehose build script. Its host tool paths are resolved through PATH for Linux Mint. The script pins its component revisions.
- The [UniXNU build driver](https://github.com/UniXNU/UniXNU/blob/46e733132a52b16fb92f12802cfbe244814e6f2b/scripts/build-xnu-4k-baseline.sh) and OneiOS kernel/build-linux.sh informed the host configuration. The cannong tree retains its own 16 KiB board definition.
- The previous cannong scaffold informed machine selection, cache geometry and the Xcode 16 IORPC header compatibility change. Preserve upstream APSL and MIT notices in patches/. The dedicated build excludes foreign peripheral translation units. It does not initialize MT6781 hardware.

## Local build result, 2026-12-14

Linux linked the developmental MT6853 kernel using the macOS 13.5 compilation profile. The initial local build used staged dependencies and incremental fixes. A subsequent run of the committed linux-build target exported both files and checked their hashes. A full unattended build from an empty prefix remains unverified.

| Local file under out/ | Bytes | SHA-256 for this build |
| --- | ---: | --- |
| cannong-kernel | 15735216 | ba4bea33705b1200b5fe5d7845a8ccfaef1d965d9c75afe85283dbbbca3229d9 |
| cannong-kernel.unstripped | 19708240 | 2a9aa6727ccce8092eefdc3dee7395df0ecc6dab4882f9699ee9efabeffebe65 |

Run `cargo run --locked -- kernel-check out/cannong-kernel` and `cargo test --locked -- --include-ignored` after export. The checker uses the object crate to require plain ARM64 MH_EXECUTE, file-backed __TEXT, and the startup and console symbols in executable __TEXT_EXEC,__text. The integration test rejects truncated, arm64e, dSYM and missing-symbol inputs. LLVM reported no undefined symbols and an LC_UNIXTHREAD PC of 0xfffffe000749f488. This virtual address is not a physical placement recommendation.

This is a kernel executable only. No loader, device tree handoff, USB gadget, iOS root or on-device boot has been validated. The compiler emitted warnings and the Linux toolchain uses development signing. Keep binaries and build logs local.

### Loader sizing

For this Linux build, kernel-check measured a 0xfe0000 byte virtual span for cannong-kernel and 0x13a8000 for its unstripped copy. Both enter at offset 0x49b488 from __TEXT. Recalculate for every build. The span includes gaps and zero-fill across nonempty 16 KiB VM segments. A linear loader must map each segment by VM offset, copy its file-backed portion and zero its tail. A flat copy of the file cannot establish that layout. The checker requires a single ARM64 LC_UNIXTHREAD PC matching executable __start. These values exclude loader workspace, boot arguments, device tree and other payloads. Physical placement still requires the live handoff map.

### Host payload regression

Run `make check-payload` with both Linux exports, the private recovery observation at out/evidence.json and [Open Mapple mapple_build](https://github.com/open-mapple/mapple_build/tree/33366bc83038e7c2edb37cd669444f9345259cbd) at ../port-references/mapple_build. The local test calls the MIT packer and ADT library by dipa-studio, the HakiOS authors and Open Mapple. It uses a temporary synthetic chosen node and keeps payloads in memory.

Both exports packed with ten nonempty segments and zero chained fixups. The packer rounds the virtual base down to a 32 MiB boundary. Consequently the entry offset from the payload base is 0x149f488, while the offset from __TEXT is 0x49b488. Under the upstream DRAM-base hypothesis all ten destinations intersect the recovery kernel_addr_mb allocation. The test expects this conflict and fails on a changed result for review. The shim may still occupy part of that reservation. Establish the resident shim extent and which pages LK actually releases before considering reuse. This test cannot establish live ownership or exercise the shim's fallback path.

The same target requires the [MIT loader reference](https://github.com/open-mapple/mapple_loader/tree/c716e66bb5f742caed897a6b8751cd95e1b1fb00) in ../port-references/mapple_loader, Clang, ld.lld and llvm-nm. It links the SPACED reference in a temporary directory for measurement only. The upstream chain address plus ELF _end was 0x400a2000 including BSS and stacks, below the first segment at 0x41004000. Both fixture layouts including boot arguments fit inside kernel_addr_mb and avoid all 21 fixed reg reservations. The broader recovery allocation overlap therefore does not demonstrate a shim collision.

There is a separate incompatibility. With the synthetic full-DRAM chosen node and the archived ramdisk base, the [loader guard](https://github.com/open-mapple/mapple_loader/blob/c716e66bb5f742caed897a6b8751cd95e1b1fb00/shim/loader.c#L171-L173) would reject both fixtures because the payload resides inside the declared managed RAM window and the base remains unchanged. This is a host evaluation of the condition. Keep the guard intact. A real port needs an independently verified managed window, live initrd and DTB boundaries, and a fresh measurement of its own shim.

### High-memory fallback comparison

The [Realme 8i RAM definition](https://github.com/open-mapple/xnu_device_realme_spaced/blob/24708959dce68bd823aa645d5a5d2395a887e506/adt.py) crosses cannong's fixed DPM-reserved block. The second check-payload fixture rounds up past that block to the next 32 MiB boundary and retains the reference upper limit. It models mp_mem4g=0 only. Both kernels pack into this 992 MiB window above 4 GiB without intersecting recovery mblocks, reported gaps or the ramdisk. This checks 64-bit addresses in the packer only. It does not exercise the shim or establish that XNU can boot there.

Of the eleven recovery requests, only zone-movable-cma-memory has an allocation window intersecting this fixture. Recovery requested 720 MiB. Android reported 458752 KiB CmaTotal through /proc/meminfo on 2026-12-14. That aggregate cannot identify a particular pool or its address. The [MediaTek Linux allocator](https://github.com/xiaomi-mt6853-devs/android_kernel_xiaomi_cannon/blob/61923102fe542f96a4a993b78760c975c0b7508f/drivers/misc/mediatek/zone_movable_cma/single_cma.c) is a hardware reference only. Establish whether the request is Linux-only or has a live owner in the native handoff. No placement is authorized by the fixture.

### Shim FDT host test

The payload test also requires a host C compiler and Device Tree Compiler (dtc on PATH or out/dtc/usr/bin/dtc). It builds the pinned loader's fdt.c and holes.c as a temporary host library without SPACED overrides. The generated tree includes the archived initrd bounds, 21 fixed ranges and 11 size-only nodes. The parser reads the four-byte recovery values and a synthetic eight-byte case above 4 GiB, rejects two-byte properties and reports an error for insufficient reservation capacity. The host run returned 14 disjoint 16 KiB exclusions covering all fixed ranges and the initrd. The host tree lies outside simulated DRAM, so this test cannot validate the physical DTB exclusion. The size-only nodes contribute no fixed addresses. The result is not a complete list of memory owners.

### MT6853 Apple device tree subset

The high-memory test now uses the pinned mkadt node helpers and serializer. It models eight observed affinities with only CPU0 running, the 13 MHz FDT timebase, the two GIC register regions relative to arm-io, and virtual timer INTID 27. The homogeneous scheduler cluster remains an assumption. The node paths and widths follow pexpert/arm/pe_fiq.c and pexpert/arm/pe_init.c in the pinned common XNU tree.

The 992 MiB fixture now assigns 991 MiB to XNU and reserves the final 1 MiB for /pram. The test decodes the ADT from both payloads and checks that the panic buffer begins exactly at the end of managed memory. This is a volatile panic buffer description only. Persistence, retrieval, timer delivery, a live memory grant, and hardware initialization remain untested. The subset omits peripheral nodes, userland identity and live boot data.

### Decode a local panic capture

For a complete 1 MiB raw /pram capture from the matching development build, run locally with the matching kernel and symbols. Use the actual slide if the loader relocates the kernel.

```bash
set -o pipefail
cannongctl pram out/capture.pram | cannongctl panic --index out/ksym --kc out/cannong-kernel --kernel out/cannong-kernel.unstripped --xnu -
```

The decoder accepts the packed v4 embedded_panic_header from osfmk/kern/debug.h (161 bytes in the MT6853 pe_init.o DWARF). It checks the full-region CRC from byte eight, rejects incoherent or malformed text and emits only the primary UTF-8 panic log. Keep captures and symbolized output private. An interrupted write may fail validation. This command cannot read phone memory or recover data after a reset.

A synthetic host capture with an independently computed zlib CRC resolved the caller to _start in the Linux development build. Device capture and persistence remain unverified.

### Panic stage replay build

Patch 0004 adds a bounded replay of the boot CPU trace to the first panic backtrace, immediately after the debugger message. Nested backtraces skip it. The panic writer uses the existing no-flush formatter. An invalid trace length suppresses replay. This depends on the panic logger already running and cannot preserve a silent hang or survive a reset by itself.

The earlier local hashes predate this change. The rebuilt Linux development kernel was 15734608 bytes (SHA-256 783c4c625a8fa17a27b46b04ccfff7e00d4b201949c68da17c6ae1d186035f90), and the unstripped copy was 19707448 bytes (7d760e8c35d706006118820dac7e8461a2aaeadca9637bd6b14973d20723956c). The object check confirms the reference from model_dep to early_console. The executable check requires the panic callback. These are build checks only.

### MTU3 diagnostic linkage

Patch 0005 and scripts/mtu3-object.sh require the aarch64-apple-darwin Rust target for both kernel build hosts. Install it with `rustup target add aarch64-apple-darwin`. The no_std diagnostic uses the same macOS 13.5 profile as XNU. The build rejects undefined Rust object dependencies. The executable checker requires both the sampler and its cached status accessor.

Only a future driver with a verified powered mapping should supply the reader. No hardware sampling occurs today. The first panic reports "MTU3: not sampled" until a reader supplies a sample. The panic path performs an atomic load without controller access. A sampled result is the last speed field or a negative diagnostic as described in src/mtu3.rs. This does not implement a USB gadget or UDP transport.

The Linux build with patch 0005 produced SHA-256 7eb9ef90421ae23d1d85d782701b6187c6340cc8de94b5a72712c4f95fabd7a2 for the development kernel and e2053b4fa3e6ba264df6a0c1d15ab4f9ecf8c6aa221c0e7c01ac73330de19a45 for the unstripped copy. Earlier hashes above refer to prior revisions.

The current Rust object exports a gated 64 KiB DMA arena validator/accessor, a range-checked cache-sync entry point, and pure MTU3 QMU descriptor helpers. It reserves 76 KiB of kernel-image BSS and computes a 16 KiB-aligned 64 KiB window at runtime; this accommodates the current linker's 4 KiB `__DATA,__bss` alignment. `patches/0007-mtu3-static-dma-arena.patch` validates every 4 KiB `ml_vtophys` translation and the 36-bit range after `arm_vm_init`, only for a development boot with `mp_usblink=1`. `patches/0008-mtu3-cache-sync.patch` connects 64-byte-aligned arena ranges to XNU's existing PoC clean and clean-plus-invalidate routines and cleans the arena during that gated startup. The full Linux kernel build and executable checker validate the Rust/C/cache-op linkage only; no QMU queue has run and there has been no device run. The kernel executable checker requires the DMA sync, cache adapter, and QMU entry points as well as the existing diagnostic symbols.

### ARM64 loader execution

Run `python3 -m pip install --target out/host-deps --only-binary=:all: unicorn==2.1.4` then `make check-handoff` with the check-payload prerequisites and llvm-objcopy. The Unicorn emulator runs only on the host. The test applies loader/headless.patch to the pinned Open Mapple shim (ios-viva by dipa-studio, MIT, see loader/LICENSE). It compiles loader_boot, identity and FDT handling without the MT6781 boot record, hardware console or inherited framebuffer. The input is a locally generated, trusted payload. This shim has no general validation for arbitrary input.

Both Linux development exports reached the first XNU instruction address in ARM64 emulation. The test checks the loader state there before continuing into startup. It supplies a stack and synthetic chosen node, maps the payload and FDT read-only, and prefills the destination with 0xa5. It compares all copied segments and zero-fill, the ADT, x0, boot argument version, memory layout, virtual device tree pointer, command line and zeroed video fields. The test neither runs LK nor establishes physical ownership, cache state, exception level, peripheral behavior or a successful XNU boot.

### First XNU startup marker in emulation

Both builds executed the entry branch, start_first_cpu, bootstrap table creation and the first call to early_console_mark in arm_init. The test read `01 arm_init entered (MMU on)` from the linked kernel's trace buffer. It checks both translation roots, granule settings and the boot argument pointer across the physical-to-virtual transition.

Unicorn 2.1.4 raised a CPU exception at the instruction following the SCTLR_EL1 write with its built-in translation. For the transition the harness uses Unicorn's virtual TLB with a software walk of XNU's actual 16 KiB bootstrap tables. It accepts only the expected L1 tables and accessible L2 blocks, supplies permissive emulator access rights and does not model hardware permission enforcement, cache attributes or a specific Redmi CPU. The trace records are emulation results only.

### Platform initialization and topology

The first run past stage 01 faulted in strlen with a null source from pe_arm_get_soc_base_phys. XNU expects device_type under arm-io. The board fixture now supplies mt6853 and the test checks the resulting platform string and SoC base in kernel memory.

The handoff test runs both kernels with the device.conf command line plus the high-window fixture flag mp_mem4g=0. A second run removes only cpus=1. Each run verifies stages 01 through 07 from the linked trace buffer, ending at entry to arm_vm_init. The version 1 ml_topology_info prefix reports one CPU with the development cap and eight without it, with CPU0 as master and one modeled cluster. This validates device tree parsing and the configured cap. Only the boot CPU executes. The emulated cluster description remains a board assumption.


### XNU memory and console startup

The host execution fixture now includes the defaults and chosen/memory-map nodes read during VM setup, a 64-byte random seed, and the separate zeroed 1 MiB panic region. The headless loader shim retains the random-seed mixing call while omitting console output and inherited framebuffer fields.

For both kernel exports, with `cpus=1` and with the cap removed, Unicorn executed XNU through stages 10 to 20. The kernel trace confirms `arm_vm_init` returned, `serial_init` returned, and kprintf startup completed. `ml_topology_info` reported one and eight discovered CPUs respectively. Final page table walks resolve kernel text and the trace buffer to the expected loaded physical segments.

The host fixture maps GICD and GICR at the DT-described physical ranges. Its synthetic GICR TYPER reports affinity zero and LAST for the boot CPU, and GICR WAKER starts awake. In the emulated RAM copy only, the harness replaces seven ICC CPU-interface MRS/MSR instructions in `pe_init_fiq` with NOPs because Unicorn cannot execute those registers. It checks startup through the kprintf marker, but this does not validate GIC interrupt delivery, redistributor wake sequencing, RWP behavior, timer interrupts, PSCI, or secondary CPU startup.

The harness emulates the ARM `AT S1E1R` instruction by walking the final XNU tables and returning the resulting address. This is a software model, not hardware MMU enforcement or a device boot. Unicorn reports a generic maximum ARM64 CPU model. The run does not establish that the real loader can provide the tested memory window or that this kernel boots on cannong. Placement remains blocked because the fixture overlaps the possible CMA allocation window.

### CDC-ECM descriptor and initial EP0 sequencer build

The software-only CDC-ECM layer in `src/usb.rs` is included in the no_std MTU3 object. The incremental `make linux-build` linked its eight exported C ABI entry points into both kernel exports. `make linux-check` accepted the stripped and unstripped Mach-O files, and `scripts/check-board.sh` confirmed the object symbols and absence of Rust runtime dependencies. No test target, phone, MTU3 register, or USB transfer was run for this milestone.

| Local file under out/ | Bytes | SHA-256 for this build |
| --- | ---: | --- |
| cannong-kernel | 15752112 | 1fd69788cdce2049093a974f1e2727482f1f4369a3adc5e1b06738aef16875f0 |
| cannong-kernel.unstripped | 19725136 | 84f5a65a1063a3b37611de9d5ea5549eed3664f6efe92ccde422920b0bf082e2 |

These are local development artifacts; keep them out of source control. The descriptor, setup decoder and packet sequencer are not yet called by XNU EP0 code, and do not establish controller ownership or USB interoperability.

### MTU3 EP0 DATAEND sequencer correction

The packet sequencer now matches the pinned MTU3 EP0 flow: it emits DATAEND
after the final IN packet, and emits SETUPPKTRDY plus DATAEND for a no-data
request. The caller waits for the controller handshake before reporting
`cannong_usb_ep0_dataend_complete`; it no longer models an explicit IN status
packet or host OUT status packet. The Linux MTU3 source is a GPL-2.0 reference
only and no implementation was copied. The XNU EP0 path still does not call
this sequencer, and no controller register or phone was used.

`make linux-build`, `make linux-check`, `scripts/check-board.sh`, and
`git diff --check` completed successfully. These are build and symbol checks;
no test target was run.

| Local file under out/ | Bytes | SHA-256 for this build |
| --- | ---: | --- |
| cannong-kernel | 15752120 | 98bb478655c6acb7629ddef25d0a0457a03a51f543f6ba6f4ec33a094d6878c6 |
| cannong-kernel.unstripped | 19725144 | 6cf39194af03c792b00cb486351457e16068dba1d221b19289a4219fc5a013a1 |

These are local development artifacts; keep them out of source control.

### Software QMU ring manager link build, 2026-12-15

After commit `425abfb`, the incremental Linux build compiled the new software-
only MTU3 QMU ring manager into the full development kernel. The ARM64 object
build confirmed there are no undefined Rust runtime symbols. `make linux-check`
passed, and `cargo run --locked -- kernel-check` accepted both exports with the
ring manager's four C ABI entry points present. The stripped image has a virtual
VM span of `0x1004000`; the unstripped image spans `0x13d4000`. Both report an
entry offset of `0x49f488` from `__TEXT`. These are kernel virtual-layout
measurements, not physical placement advice.

| Local file under `out/` | Bytes | SHA-256 |
| --- | ---: | --- |
| `cannong-kernel` | 15806664 | `a01ed11a0fb4a43567e970cd8cef7b4f769ada9c7660c22dfd65e84f3e260da5` |
| `cannong-kernel.unstripped` | 19794896 | `bf0e66a1640eaeafae75aafd54ed95911ea04c27a4af0a2d8fb7626ab3ad972f` |

This verifies compilation and linkage only. No test target, MTU3 register,
phone boot, QMU transfer, USB gadget, or safe physical load window has been
validated. Keep these local build artifacts out of source control.
