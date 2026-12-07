#!/usr/bin/env bash
set -euo pipefail
VERSION="v0.11.0"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET="$ROOT/crates/flux-app/resources/engine"
mkdir -p "$TARGET"
OS="$(uname -s)"
ARCH="$(uname -m)"
case "$OS-$ARCH" in
  Darwin-arm64)  ASSET="clash-rs-aarch64-apple-darwin" ;;
  Darwin-x86_64) ASSET="clash-rs-x86_64-apple-darwin" ;;
  Linux-x86_64)  ASSET="clash-rs-x86_64-unknown-linux-gnu" ;;
  Linux-aarch64) ASSET="clash-rs-aarch64-unknown-linux-gnu" ;;
  *) echo "Unsupported platform: $OS-$ARCH"; exit 1 ;;
esac
curl -fL --retry 3 -o "$TARGET/clash-rs" \
  "https://github.com/Watfaq/clash-rs/releases/download/$VERSION/$ASSET"
chmod +x "$TARGET/clash-rs"
echo "Engine written to $TARGET/clash-rs"
