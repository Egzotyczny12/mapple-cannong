# Open Mapple for Redmi Note 9T (cannong)

[Tracker page](https://hackios.appaiproxy.com/device/redmi-note-9t)
Research fork for MT6853. No bootable cannong image exists here. Use the Makefile for the cannong kernel target. The XML manifests still select upstream boards. Do not install their images on this phone. Unlocking or writing userdata can erase Android data.

See [hardware evidence, pinned references and plan](REFS.md) and [upstream instructions for other phones](UPSTREAM.md).

The [Linux build result](BUILD.md#local-build-result-2026-12-14) records a linked ARM64 development kernel and the checks performed on it.

## Host diagnostics

Build with Cargo and run `cargo test`. Install the MIT-licensed op10tool and oneios-tool from the akshaynexus revisions in REFS.md. The dispatcher uses clap and delegates formats and transport to those tools. Set IOSPLUS10_ROOT to the absolute path of the matching checkout for live native logging. Its script configures a host network interface and can send time and keepalive packets.

Install the pinned host tools with:

```sh
cargo install --git https://github.com/akshaynexus/iOSPlus10 --rev 146e889430bab755329dde7104cc0fa002f44bfb op10tool
cargo install --git https://github.com/akshaynexus/OneiOS --rev b948ddff02bd72a468ff755ec1b44f428212816e oneios-tool
```

The first-boot logging audit and the MTU3 transport gate are in
[docs/BOOT-DEBUG-PORT.md](docs/BOOT-DEBUG-PORT.md). The native USB logger is not
ready for a phone boot yet.

The [display port notes](docs/DISPLAY-PORT.md) record the J22 panel evidence
and the inherited-framebuffer path for the first native console.

## Host-side ADT augmentation

`cannongctl adt-add-peripherals BASE.adt OUTPUT.adt` adds the statically mapped
MT6853 GPIO, keypad, APIRQ/EINT, SPI4, FTS and Mali node properties, the PMIC
interrupt route, a gated framebuffer candidate, and gated UFSHCI and GPU
power-state register ranges to a local Apple Device Tree. It uses the pinned MIT
`xnuloader::adt::Node` parser from OneiOS. It does not create a kernel or boot
image, set ownership grants, or establish that a future LK handoff owns these
blocks. The utility has not been run on a live or production ADT; keep its
output as an unbooted research artifact. See
[the ADT notes](docs/DEVICE-TREE-PORT.md).

The staged MT6853 Mali probe in `patches/0018-mt6853-mali-info.patch` is
default-off, reads only architected GPU identity/feature registers, and requires
a future loader to grant exclusive ownership after proving the GPU is already
powered and clocked. It has not been built or run.

`patches/0019-mt6853-gpu-state.patch` stages a separate read-only snapshot of
the MT6853 MFG power domains, PLL/mux, bus protection, and MFGCFG state. It
requires `mp_gpu_state=1` plus an exact `cannong-gpu-state-owned=1` grant on
`/mapple-gpu-state`; the ADT editor rejects and never adds that grant. The
loader has not established those mappings or supplied the grant, so this
probe also remains inactive and unbuilt.

Preview commands without contacting a phone.

```sh
cargo run -- --dry-run boot-log --file AREA.bin
cargo run -- --dry-run log --follow
cargo run -- --dry-run ctl bootlog
cargo run -- --dry-run panic --kc kernel.kc --kernel xnu.macho panic.txt
cargo run -- --dry-run panic --fetch --kc kernel.kc --kernel xnu.macho
cargo run -- --boot hosted --dry-run log --follow
cargo run -- --dry-run phone image-check
```

The hosted mode is for OneiOS reference sessions. It does not install OneiOS. Use matching kernel symbols for each capture. Never publish raw logs or vendor files.

Native panic fetch examines the decoded slots and selects the highest boot number marked PANIC. Hosted fetch sends the current xnuhost log to the symbolizer. A rotated session requires an archived capture. The temporary capture is removed when the command exits.

## MT6853 platform checks

Run `rustup target add aarch64-apple-ios`, then `scripts/check-board.sh /path/to/xnu_kernel_mediatek_common` with Clang, LLVM tools, Git and patch installed. Use the common kernel revision in [REFS.md](REFS.md). The script works in a temporary directory. It applies the patch to an archive and compiles board-header probes and the Rust USB diagnostic. It does not compile the whole XNU kernel.

Run `cargo test --locked` for host checks. Run `cargo run --locked -- memory /path/to/evidence.json` against the local recovery observation described in [the platform notes](PLATFORM.md). A recognized snapshot returns 2 because it cannot establish a safe load window.

For a future complete loader capture, use `cargo run --locked -- handoff-check /path/to/handoff.json --capture /path/to/sanitized-capture.json`. The checker verifies the capture SHA-256 and internal range consistency only; it does not select or approve a boot placement. The required fields and limits are in [the handoff report format](docs/HANDOFF-REPORT.md).

## Kernel development

Place the two [pinned repositories](REFS.md) in a sibling directory named `port-references` as `mapple_build` and `xnu_kernel_mediatek_common`. To use another directory set `CANNONG_REFS` to an absolute path. Git must have both commits locally. The script stages their Git archives in a temporary tree and applies the patches there.

- `make check-console` selects `mapple_cannong-userdebug`, builds the patched early console with Clang and runs the host harness. Requires Clang, Git, Bash, Make and LLVM nm or macOS nm.
- `make check` also runs Cargo tests and the board checks above.
- `make kernel` requests only the upstream development kernel. It uses macOS, Xcode with iig, KDK 13.5 (22G74) and network access to the build helper. See [build environments](BUILD.md) for the Darwin job and Linux cross-build.

The tested `out/cannong-console.o` is a relocatable ARM64 object. No image, installer or USB transfer is part of these targets.
