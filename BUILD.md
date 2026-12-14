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
| cannong-kernel | 15734568 | 44b69e9fd6529e617f4e8c4099fad5550195bd13d4d4cf9e7f0b0e88db7aa9de |
| cannong-kernel.unstripped | 19707328 | 16215d1b0eab02f7d8bcba79f9d073eaecbec78855e26537fb0d9052723630df |

Run `cargo run --locked -- kernel-check out/cannong-kernel` and `cargo test --locked -- --include-ignored` after export. The checker uses the object crate to require plain ARM64 MH_EXECUTE, file-backed __TEXT, and the startup and console symbols in executable __TEXT_EXEC,__text. The integration test rejects truncated, arm64e, dSYM and missing-symbol inputs. LLVM reported no undefined symbols and an LC_UNIXTHREAD PC of 0xfffffe000749f488. This virtual address is not a physical placement recommendation.

This is a kernel executable only. No loader, device tree handoff, USB gadget, iOS root or on-device boot has been validated. The compiler emitted warnings and the Linux toolchain uses development signing. Keep binaries and build logs local.

### Loader sizing

For this Linux build, kernel-check measured a 0xfe0000 byte virtual span for cannong-kernel and 0x13a8000 for its unstripped copy. Both enter at offset 0x49b488 from __TEXT. Recalculate for every build. The span includes gaps and zero-fill across nonempty 16 KiB VM segments. A linear loader must map each segment by VM offset, copy its file-backed portion and zero its tail. A flat copy of the file cannot establish that layout. The checker requires a single ARM64 LC_UNIXTHREAD PC matching executable __start. These values exclude loader workspace, boot arguments, device tree and other payloads. Physical placement still requires the live handoff map.

### Host payload regression

Run `make check-payload` with both Linux exports, the private recovery observation at out/evidence.json and [Open Mapple mapple_build](https://github.com/open-mapple/mapple_build/tree/33366bc83038e7c2edb37cd669444f9345259cbd) at ../port-references/mapple_build. The local test calls the MIT packer and ADT library by dipa-studio, the HakiOS authors and Open Mapple. It uses a temporary synthetic chosen node and keeps payloads in memory.

Both exports packed with ten nonempty segments and zero chained fixups. The packer rounds the virtual base down to a 32 MiB boundary. Consequently the entry offset from the payload base is 0x149f488, while the offset from __TEXT is 0x49b488. Under the upstream DRAM-base hypothesis all ten destinations intersect the recovery kernel_addr_mb allocation. The test expects this conflict and fails on a changed result for review. The shim may still occupy part of that reservation. Establish the resident shim extent and which pages LK actually releases before considering reuse. This test cannot establish live ownership or exercise the shim's fallback path.

The same target requires the [MIT loader reference](https://github.com/open-mapple/mapple_loader/tree/c716e66bb5f742caed897a6b8751cd95e1b1fb00) in ../port-references/mapple_loader, Clang, ld.lld and llvm-nm. It links the SPACED reference in a temporary directory for measurement only. The upstream chain address plus ELF _end was 0x400a2000 including BSS and stacks, below the first segment at 0x41004000. Both fixture layouts including boot arguments fit inside kernel_addr_mb and avoid all 21 fixed reg reservations. The broader recovery allocation overlap therefore does not demonstrate a shim collision.

There is a separate incompatibility. With the synthetic full-DRAM chosen node and the archived ramdisk base, the [loader guard](https://github.com/open-mapple/mapple_loader/blob/c716e66bb5f742caed897a6b8751cd95e1b1fb00/shim/loader.c#L171-L173) would reject both fixtures because the payload resides inside the declared managed RAM window and the base remains unchanged. This is a host evaluation of the condition. Keep the guard intact. A real port needs an independently verified managed window, live initrd and DTB boundaries, and a fresh measurement of its own shim.
