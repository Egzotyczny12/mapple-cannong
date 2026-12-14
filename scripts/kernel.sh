#!/usr/bin/env bash
# Stage only pinned sources in a private, disposable build tree.
set -eo pipefail
cd "$(dirname "$0")/.."
root=$PWD
refs=${CANNONG_REFS:-"$root/../port-references"}
case "${1:-check}" in check|kernel) ;; *) echo "usage: $0 [check|kernel]" >&2; exit 2;; esac
stage=$(mktemp -d /tmp/cannong.XXXXXXXX)
trap 'rm -rf "$stage"' EXIT
k=$stage/kernel/mediatek/common
soc=$stage/kernel/mediatek/mt6853
mkdir -p "$stage/build/mapple" "$k" "$soc/osfmk"
git -C "$refs/mapple_build" archive 33366bc83038e7c2edb37cd669444f9345259cbd | tar xf - -C "$stage/build/mapple"
git -C "$refs/xnu_kernel_mediatek_common" archive 9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c | tar xf - -C "$k"
git init -q "$k"
for patch in "$root"/patches/*.patch; do git -C "$k" apply --whitespace=error "$patch"; done
# Share the open assembly and pmap profile only. Device drivers are excluded by 0003.
cp "$k/config/MASTER.arm64.mt6781" "$k/config/MASTER.arm64.mt6853"
# mka enumerates tracked files in both layers. The common patch supplies
# the whole target so there are no SoC overlay files to copy yet.
if [ "${1:-check}" = kernel ]; then "$root/scripts/mtu3-object.sh" "$k/cannong_mtu3.o"; fi
git -C "$k" add -f .
git init -q "$soc"
echo 'MT6853 changes currently live in the patched common kernel.' > "$soc/README"
git -C "$soc" add README
cp -R device "$stage/"
cd "$stage"
source build/mapple/envsetup.sh
lunch mapple_cannong-userdebug
test "$TARGET_DEVICE" = cannong
test "$TARGET_INSTALL" = dev
machine=$(awk '$1 == "machine" { print $2 }' "$TARGET_DEVICE_DIR/device.conf")
test "$machine" = MT6853
cd "$k"
flags=$(awk -v key="MACHINE_FLAGS_ARM64_$machine" '$1 == key {print $3, $4}' makedefs/MakeInc.def)
test "$flags" = '-DARM64_BOARD_CONFIG_MT6853 -march=armv8.2-a+crypto'
grep -Eq '^SUPPORTED_ARM64_MACHINE_CONFIGS .* MT6853$' makedefs/MakeInc.def
# Use the actual machine flags and kernel headers for the Mach-O build.
clang -target arm64-apple-darwin -ffreestanding -DKERNEL $flags -Ipexpert -Iosfmk -IEXTERNAL_HEADERS -Ibsd \
    -Werror -mgeneral-regs-only -fno-stack-protector -O2 -c osfmk/arm64/early_console.c -o "$stage/console.o"
nmtool=llvm-nm
if [ "$(uname -s)" = Darwin ]; then nmtool=nm; fi
"$nmtool" "$stage/console.o" | grep ' T _early_console_mark'
test -z "$("$nmtool" -u "$stage/console.o")"
# Exercise the identical C code with host headers instead of Darwin mach types.
clang -Werror -D_PEXPERT_ARM_BOARD_CONFIG_H -DMT6853 -idirafter osfmk -idirafter pexpert \
    "$root/tests/console.c" osfmk/arm64/early_console.c -o "$stage/check-console"
"$stage/check-console"
"$stage/check-console" disabled
mkdir -p "$root/out"
cp "$stage/console.o" "$root/out/cannong-console.o"
echo "MT6853 ARM64 console and host tests passed"
cd "$stage"
if [ "${1:-check}" = kernel ]; then
    if [ "$(uname -s)" != Darwin ] || ! command -v xcrun >/dev/null; then
        echo 'Open Mapple kernel link requires macOS, Xcode with iig and KDK 13.5 22G74. Console object only.' >&2
        exit 1
    fi
    unset KERNEL
    export IPSW="$stage/unused-kernel-only"
    export ARCH_STRING_FOR_CURRENT_MACHINE_CONFIG=arm64
    if ! mka kernel; then
        log="$OUT/obj/kernel/build.log"
        if [ -f "$log" ]; then
            grep -Ei 'error:|undefined symbols|fatal:|failed|not found' "$log" | head -60 || true
            tail -35 "$log"
        fi
        exit 1
    fi
    test -s "$OUT/kernel"
    test "$(xcrun lipo -archs "$OUT/kernel")" = arm64
    (cd "$root" && cargo run --locked -- kernel-check "$OUT/kernel")
    cp "$OUT/kernel" "$root/out/cannong-kernel"
fi
