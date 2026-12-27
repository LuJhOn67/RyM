#!/bin/bash
# Packs the Linux player into ~/RyM-Engine-linux-x86_64.tar.gz. Run on Linux after:
#   cargo build --release                                                                   (in engine-player)
#   cargo build --release --bin RyM-Login --no-default-features --features webview          (in RyM's folder)
set -e
here=$(cd "$(dirname "$0")/.." && pwd)
rym=$here/..
out=$(mktemp -d)/RyM-Engine
mkdir "$out"
cp "$here/target/release/rym-engine" "$rym/target/release/RyM-Login" "$out/"
strip "$out/rym-engine" "$out/RyM-Login"
cp "$rym/assets/icons/rym-slint.png" "$out/rym-engine.png"
cp "$rym/LICENSE" "$rym/THIRD_PARTY_NOTICES.md" "$here/packaging/install.sh" "$here/packaging/README.txt" "$out/"
chmod +x "$out/install.sh"
tar czf ~/RyM-Engine-linux-x86_64.tar.gz -C "$(dirname "$out")" RyM-Engine
ls -la "$out" ~/RyM-Engine-linux-x86_64.tar.gz
