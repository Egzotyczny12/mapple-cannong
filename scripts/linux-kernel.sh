#!/usr/bin/env bash
# Host glue for xnu-linux-toolchain and Open Mapple. Never runs as root.
set -eo pipefail
cd "$(dirname "$0")/.."
root=$PWD
original_path=$PATH
work=${CANNONG_LINUX_WORK:-$HOME/.local/share/iosonand/linux}
[[ "$work" = /* && "$work" != *" "* ]] || { echo "Use an absolute build path without spaces" >&2; exit 2; }
mkdir -p "$work"
cd "$work"
export XNU_LINUX_PREFIX="$work/prefix"
if [[ -d deps/usr/bin ]]; then
    export PATH="$work/deps/usr/bin:$PATH"
    export BISON_PKGDATADIR="$work/deps/usr/share/bison"
    export LD_LIBRARY_PATH="$work/deps/usr/lib/x86_64-linux-gnu${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi
fetch() {
    local path=$1 url=$2 sha=$3
    if [[ ! -e $path ]]; then
        git init -q "$path"
        git -C "$path" fetch -q --depth=1 "https://github.com/$url.git" "$sha"
        git -C "$path" checkout -q --detach FETCH_HEAD
    fi
    [[ $(git -C "$path" rev-parse HEAD) = "$sha" ]] || { echo "$path revision mismatch" >&2; exit 1; }
}
if [[ $1 = prepare ]]; then
    fetch toolchain Allenwdk/xnu-linux-toolchain 961412e84745aa1a4c9a8183b583cbb6c7c95ba5
    fetch availability apple-oss-distributions/AvailabilityVersions 933f9360f1b70dfbda5548386a3d65e0358b4f7d
    fetch libdispatch apple-oss-distributions/libdispatch 30fe6a7d945340ce69cef121132f049e810089a5
    fetch xnu open-mapple/xnu_kernel_mediatek_common 9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c
    # Later patches change earlier hunks. Compare the complete patch result.
    check=$(mktemp -d "$work/check.XXXXXXXX")
    trap 'rm -rf "$check"' EXIT
    git clone --quiet --shared xnu "$check"
    git -C "$check" apply "$root"/patches/*.patch
    git -C "$check" apply "$work"/toolchain/patches/xnu/*.patch
    if [[ -z $(git -C xnu status --porcelain) ]]; then
        git -C xnu apply "$root"/patches/*.patch
        git -C xnu apply "$work"/toolchain/patches/xnu/*.patch
    fi
    git -C "$check" diff --name-only -z HEAD > "$check/.git/paths"
    while IFS= read -r -d '' path; do cmp "$check/$path" "xnu/$path"; done < "$check/.git/paths"
    cmp "$check/osfmk/vm/vm_link_compat.c" xnu/osfmk/vm/vm_link_compat.c
    cp -n xnu/config/MASTER.arm64.mt{6781,6853}
    cmp xnu/config/MASTER.arm64.mt{6781,6853}
    while read -r name repo sha; do fetch "prefix/src/$name" "$repo" "$sha"; done <<'PINS'
cctools-port tpoechtrager/cctools-port 7c795a0577400813459beed403ac1399197cd9a5
libdispatch apple/swift-corelibs-libdispatch 20b4c8b2e168a20a661edf8ce9c2bcc6dc79793b
lzfse lzfse/lzfse e634ca58b4821d9f3d560cdc6df5dec02ffc93fd
mig markmentovai/bootstrap_cmds f337e600741638896fb6056ce87c6479f74b89a3
ninja ninja-build/ninja 936d322f8da93e9fa3a9988f89c124044bac5521
tcsh tcsh-org/tcsh deb2ee64d601c20fc4b9c902820223097a3f3e9b
unifdef fanf2/unifdef 08d12cd3059fe072929ea001ad9833f5487fd355
PINS
    if [[ ! -x prefix/cctools/bin/ld || ! -f prefix/env.sh ]]; then
        bash toolchain/bootstrap.sh --jobs "${JOBS:-3}"
    fi
    sed -i -E 's@echo /usr/sbin/([a-z0-9]+)@command -v \1@g;s@exec /usr/sbin/clang@exec clang@' prefix/bin/xcrun
    PATH="$work/prefix/bin:$PATH" make -C availability install OBJROOT="$work/av" SYMROOT="$work/av" \
        DSTROOT="$work/sdk" CMAKE="$(command -v cmake)" NINJA="$(command -v ninja)"
    mkdir -p .cache refer scripts
    ln -sfn ../xnu .cache/xnu-work
    ln -sfn ../sdk .cache/fakeroot
    ln -sfn ../libdispatch refer/libdispatch
    cp toolchain/scripts/build-firehose-linux.sh scripts/
    sed -i "s/arm64-apple-ios17.0/arm64-apple-macos13.5/" scripts/build-firehose-linux.sh
    exit
fi
source "$work/prefix/env.sh"
unset CCC_OVERRIDE_OPTIONS
export UNIXNU_SDKROOT="$work/sdk" PLATFORM=MacOSX MIG="$XNU_LINUX_PREFIX/bin/mig" MIGCOM="$XNU_LINUX_PREFIX/bin/migcom"
if [[ -d deps/usr/include ]]; then
    export HOST_COMPAT_CFLAGS="$HOST_COMPAT_CFLAGS -I$work/deps/usr/include"
    export HOST_COMPAT_LIBS="$HOST_COMPAT_LIBS -L$work/deps/usr/lib/x86_64-linux-gnu"
fi
args=(PLATFORM=MacOSX FAKEROOT_DIR="$work/sdk" ARCH_CONFIGS=ARM64 MACHINE_CONFIGS=MT6853 KERNEL_CONFIGS=DEVELOPMENT
      ARCH_STRING_FOR_CURRENT_MACHINE_CONFIG=arm64 RC_DARWIN_KERNEL_VERSION=22.6.0 RC_ProjectSourceVersion=8796.141.3
      MAKEJOBS="-j${JOBS:-3}" BUILD_LTO=0 BUILD_DSYM=0 BUILD_WERROR=0 TIGHTBEAMC=tightbeamc-not-supported
      MEMORY_SIZE="$(( $(getconf _PHYS_PAGES) * $(getconf PAGE_SIZE) ))" SYSCTL_HW_PHYSICALCPU="$(nproc)" SYSCTL_HW_LOGICALCPU="$(nproc)")
case $1 in
check)
    cd macos-obj/DEVELOPMENT_ARM64_MT6853
    llvm-nm osfmk/DEVELOPMENT/arm_init.o | grep " U _cannong_mtu3_probe$"
    llvm-nm osfmk/DEVELOPMENT/arm_init.o | grep " U _cannong_mtu3_dma_reserve$"
    llvm-nm osfmk/DEVELOPMENT/arm_init.o | grep " U _cannong_mtu3_dma_sync$"
    llvm-nm osfmk/DEVELOPMENT/arm_init.o | grep " T _cannong_mtu3_dma_cache_sync$"
    llvm-nm osfmk/DEVELOPMENT/arm_init.o | grep " U _CleanPoC_DcacheRegion$"
    llvm-nm osfmk/DEVELOPMENT/arm_init.o | grep " U _FlushPoC_DcacheRegion$"
    llvm-nm osfmk/DEVELOPMENT/arm_init.o | grep " U _ml_io_map_with_prot$"
    # Match the caller and provider in objects produced by XNU's own make rules.
    for pair in osfmk/arm_init:osfmk/early_console:cannong_console_replay \
                osfmk/model_dep:osfmk/early_console:cannong_console_replay \
                pexpert/pe_serial:osfmk/early_console:cannong_scanout_valid \
                osfmk/sleh:pexpert/pe_fiq:mapple_vtimer_intid; do
        IFS=: read -r caller provider symbol <<<"$pair"
        for name in "$caller" "$provider"; do
            file="${name%/*}/DEVELOPMENT/${name#*/}.o"
            file -b "$file" | grep -q '^Mach-O 64-bit arm64 object'
            kind='[ST]'
            if [[ "$name" = "$caller" ]]; then kind=U; fi
            llvm-nm "$file" | grep -E " $kind _${symbol}$"
        done
    done
    ;;
headers)
    mkdir -p sdk/usr/local/include/os sdk/usr/include
    for f in libdispatch/os/*.h; do
        if [[ -f sdk/usr/local/include/os/${f##*/} ]]; then continue; fi
        unifdef -DKERNEL=1 -DOS_FIREHOSE_SPI=1 -DOS_VOUCHER_ACTIVITY_SPI_TYPES=1 -UOS_VOUCHER_ACTIVITY_SPI "$f" >"sdk/usr/local/include/os/${f##*/}" || test $? = 1
    done
    for dir in sdk/usr/include xnu/bsd/pthread/libpthread_staged xnu/bsd/hfs_staged; do
        cp -f prefix/include/compat/TargetConditionals.h "$dir/"
    done
    make -C xnu installhdrs SDKROOT=macosx "${args[@]}" OBJROOT="$work/obj" SYMROOT="$work/sym" DSTROOT="$work/sdk"
    bash scripts/build-firehose-linux.sh
    ;;
build)
    "$root/scripts/mtu3-object.sh" "$work/xnu/cannong_mtu3.o"
    # Keep the C/C++ ABI declaration sourced from this repository's public header.
    cp "$root/include/cannong_fts8719.h" "$work/xnu/iokit/Kernel/arm/hid/cannong_fts8719.h"
    mkdir -p "$work/hostbin"
    command -v gawk >/dev/null || { echo "GNU awk required to generate init_sysent.c" >&2; exit 1; }
    ln -sf "$(command -v gawk)" "$work/hostbin/awk"
    export PATH="$work/hostbin:$PATH"
    # Open Mapple uses the macOS XNU profile, even on the phone.
    # xcrun's Linux shim needs an iPhoneOS SDK name to pick the cross compiler.
    mkdir -p sdk/usr/local/include/kernel
    ln -sfn ../os sdk/usr/local/include/kernel/os
    ln -sfn ../firehose sdk/usr/local/include/kernel/firehose
    sed -E 's/^(#define TARGET_OS_OSX) 0/\1 1/;s/^(#define TARGET_OS_(IPHONE|IOS|EMBEDDED)) 1/\1 0/' \
        prefix/include/compat/TargetConditionals.h > sdk/usr/include/TargetConditionals.h
    for dir in xnu/bsd/pthread/libpthread_staged xnu/bsd/hfs_staged; do
        cmp -s sdk/usr/include/TargetConditionals.h "$dir/TargetConditionals.h" || cp sdk/usr/include/TargetConditionals.h "$dir/"
    done
    make -C xnu build SDKROOT=iphoneos \
        DEPLOYMENT_TARGET_FLAGS="-target arm64-apple-macos13.5 -DXNU_TARGET_OS_OSX" \
        DEPLOYMENT_LINKER_FLAGS="-Wl,-macosx_version_min,13.5" \
        CFLAGS_EXTRA="-Wno-reserved-identifier" "${args[@]}" OBJROOT="$work/macos-obj" SYMROOT="$work/macos-sym" DSTROOT="$work/dst"
    (cd "$root" && env PATH="$original_path" "$root/scripts/export-linux.sh")
    ;;
*) echo "usage: $0 prepare|headers|build|check" >&2; exit 2;;
esac
