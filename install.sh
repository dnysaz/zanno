#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"
cargo install --path . --force

ZANNO_BIN="$(command -v zanno || true)"
if [ -z "$ZANNO_BIN" ]; then
  ZANNO_BIN="$HOME/.cargo/bin/zanno"
fi
BIN_DIR="$(dirname "$ZANNO_BIN")"
ln -sf "$ZANNO_BIN" "$BIN_DIR/zn"

echo
echo "zanno installed (short alias: zn)."
if ! command -v zanno >/dev/null 2>&1; then
  echo "If 'zanno' or 'zn' is not found, add this to your shell profile:"
  echo "  export PATH=\"\$HOME/.cargo/bin:\$PATH\""
fi
echo
echo "Run:  zanno --help   or   zn --help"
