#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
kernel=${1:-${CANNONG_REFS:-../port-references}/xnu_kernel_mediatek_common}
rev=9b1d659fda5e5e723fc5f6e8f79e0d9b43161a2c
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
git -C "$kernel" archive "$rev" bsd osfmk pexpert EXTERNAL_HEADERS > "$out/kernel.tar"
tar xf "$out/kernel.tar" -C "$out"
patch -s -d "$out" -p1 --fuzz=0 < patches/0001-mt6853-gic.patch
for soc in 6853 6781; do
    clang -target arm64-apple-darwin -ffreestanding -DKERNEL -DARM64_BOARD_CONFIG_MT$soc \
        -I"$out/pexpert" -I"$out/osfmk" -I"$out/EXTERNAL_HEADERS" -I"$out/bsd" \
        -Werror -x c -c -o "$out/$soc.o" - <<'C'
#include <pexpert/arm64/board_config.h>
_Static_assert(MAX_CPUS == 8 && HAS_GIC_V3 == 1, "board geometry");
#ifdef ARM64_BOARD_CONFIG_MT6853
#if !defined(MT6853) || defined(MT6781)
#error incorrect SoC dispatch
#endif
_Static_assert(MAPPLE_VTIMER_INTID == 27, "cannong virtual timer");
#else
_Static_assert(MAPPLE_VTIMER_INTID == 19, "upstream default changed");
#endif
unsigned timer_intid(void) { return MAPPLE_VTIMER_INTID; }
C
    file "$out/$soc.o"
done
cc -std=c11 -Wall -Wextra -Werror -Iinclude -x c -c -o "$out/fts8719-abi.o" - <<'C'
#include <stddef.h>
#include "cannong_fts8719.h"
_Static_assert(sizeof(struct cannong_fts8719_contact) == 8, "Rust contact ABI");
_Static_assert(offsetof(struct cannong_fts8719_contact, x) == 2, "contact x ABI");
_Static_assert(offsetof(struct cannong_fts8719_contact, y) == 4, "contact y ABI");
_Static_assert(offsetof(struct cannong_fts8719_frame, contacts) == 2, "frame contacts ABI");
_Static_assert(sizeof(struct cannong_fts8719_frame) == 82, "Rust frame ABI");
_Static_assert(CANNONG_FTS8719_WIRE_BYTES == CANNONG_FTS8719_WIRE_REPORT_BYTES + 2, "wire CRC ABI");
C
rustc --edition 2021 --target aarch64-apple-ios -C panic=abort -C no-redzone=yes -O --crate-type lib --emit=obj -o "$out/mtu3.o" src/mtu3.rs
llvm-nm "$out/mtu3.o" | grep ' T _cannong_mtu3_snapshot'
llvm-nm "$out/mtu3.o" | grep ' T _cannong_usb_device_descriptor'
llvm-nm "$out/mtu3.o" | grep ' T _cannong_usb_ecm_config_descriptor'
llvm-nm "$out/mtu3.o" | grep ' T _cannong_usb_ep0_handle'
llvm-nm "$out/mtu3.o" | grep ' T _cannong_usb_ep0_commit'
llvm-nm "$out/mtu3.o" | grep ' T _cannong_usb_ep0_transfer_begin'
llvm-nm "$out/mtu3.o" | grep ' T _cannong_usb_ep0_next'
llvm-nm "$out/mtu3.o" | grep ' T _cannong_usb_ep0_tx_complete'
llvm-nm "$out/mtu3.o" | grep ' T _cannong_usb_ep0_dataend_complete'
llvm-nm "$out/mtu3.o" | grep ' T _cannong_fts8719_parse'
llvm-nm "$out/mtu3.o" | grep ' T _cannong_fts8719_decode_wire'
if llvm-nm -u "$out/mtu3.o" | grep .; then
    echo 'Unexpected runtime dependencies' >&2
    exit 1
fi
