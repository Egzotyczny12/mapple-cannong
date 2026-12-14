#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=13.5
rustc --edition 2021 --target aarch64-apple-darwin -C panic=abort -C no-redzone=yes \
    -C force-frame-pointers=yes -O --crate-type lib --emit=obj -o "$1" src/mtu3.rs
reader=nm
if [[ $(uname) = Linux ]]; then reader=llvm-nm; fi
undefined=$("$reader" -u "$1")
if [[ -n "$undefined" ]]; then
    echo 'Unexpected Rust runtime dependency' >&2
    exit 1
fi
