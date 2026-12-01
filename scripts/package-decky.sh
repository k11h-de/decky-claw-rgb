#!/bin/bash
# Builds the Decky plugin ZIP: dist/claw-rgb-<version>.zip
# Needs: Rust + cargo-zigbuild (or a Linux x86_64 host with plain cargo), Node/npm, zip.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
VERSION="$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' decky/package.json | head -1)"
TARGET=x86_64-unknown-linux-gnu
# keep local folder names (and the user name in them) out of the published binary
# (CARGO_ENCODED_RUSTFLAGS: flags separated by 0x1F, so folder names may contain spaces)
SEP=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo${SEP}--remap-path-prefix=$ROOT=/src${SEP}--remap-path-prefix=$HOME=/home"
unset RUSTFLAGS

if [ "$(uname -s)" = "Linux" ] && [ "$(uname -m)" = "x86_64" ]; then
  cargo build --release
  BIN="target/release/claw-licht"
else
  cargo zigbuild --release --target "$TARGET.2.28"
  BIN="target/$TARGET/release/claw-licht"
fi

(cd decky && { npm ci --no-audit --no-fund || npm install --no-audit --no-fund; } && npm run build)

STAGE="$(mktemp -d)"
PLUG="$STAGE/claw-rgb"
mkdir -p "$PLUG/bin" "$PLUG/dist"
cp decky/plugin.json decky/package.json decky/main.py "$PLUG/"
cp decky/dist/index.js "$PLUG/dist/"
cp "$BIN" "$PLUG/bin/claw-licht"
chmod 755 "$PLUG/bin/claw-licht"
cp LICENSE "$PLUG/LICENSE"
cp .github/README.md "$PLUG/README.md"

mkdir -p dist
OUT="$ROOT/dist/claw-rgb-$VERSION.zip"
(cd "$STAGE" && zip -qr -X "$OUT" claw-rgb)
echo "$OUT"
