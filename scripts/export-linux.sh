#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
work=${CANNONG_LINUX_WORK:-$HOME/.local/share/iosonand/linux}
kernel="$work/macos-obj/DEVELOPMENT_ARM64_MT6853/kernel.development.mt6853"
mkdir -p out
for suffix in '' .unstripped; do
    cargo run --locked -- kernel-check "$kernel$suffix"
done
for suffix in '' .unstripped; do
    cp "$kernel$suffix" "out/cannong-kernel$suffix"
done
(cd out && sha256sum cannong-kernel cannong-kernel.unstripped > SHA256SUMS && sha256sum -c SHA256SUMS)
