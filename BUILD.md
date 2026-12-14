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
