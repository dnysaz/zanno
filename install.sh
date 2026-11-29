#!/bin/sh
# zanno installer — works both from a local checkout and via:
#   curl -fsSL https://dnysaz.github.io/zanno-web/install.sh | sh
set -eu

REPO="dnysaz/zanno"
BASE_URL="${ZANNO_BASE_URL:-https://github.com/$REPO}"
VERSION="${ZANNO_VERSION:-latest}"
CARGO_BIN="${CARGO_HOME:-$HOME/.cargo}/bin"
INSTALL_DIR="${ZANNO_INSTALL_DIR:-$CARGO_BIN}"
ALIAS="zn"

say() { printf '%s\n' "$*"; }
fail() {
  printf 'zanno installer: %s\n' "$*" >&2
  exit 1
}

finish() {
  if [ -x "$INSTALL_DIR/zanno" ]; then
    ver=$("$INSTALL_DIR/zanno" --version 2>/dev/null || printf 'unknown')
    say "$ver installed to $INSTALL_DIR/zanno"
    say "Short alias: $INSTALL_DIR/$ALIAS"
  fi
  case ":$PATH:" in
    *":$INSTALL_DIR:"*) ;;
    *) say "Add to your shell profile: export PATH=\"$INSTALL_DIR:\$PATH\"" ;;
  esac
  say "Run:  zanno --help   or   zn --help"
}

# Building from a checkout: detect a real script file next to Cargo.toml.
script_path=""
if [ -f "$0" ]; then
  script_path=$0
fi
script_dir=""
if [ -n "$script_path" ]; then
  script_dir=$(CDPATH= cd -- "$(dirname -- "$script_path")" 2>/dev/null && pwd || printf '')
fi
if [ -n "$script_dir" ] && [ -f "$script_dir/Cargo.toml" ] &&
  grep -q '^name = "zanno"' "$script_dir/Cargo.toml" 2>/dev/null; then
  say "Building zanno from local source..."
  command -v cargo >/dev/null 2>&1 || fail "cargo is required to build from source"
  (cd "$script_dir" && cargo install --path . --force)
  installed_bin="$CARGO_BIN/zanno"
  if [ ! -x "$installed_bin" ]; then
    installed_bin=$(command -v zanno || printf '%s' "$CARGO_BIN/zanno")
  fi
  mkdir -p "$INSTALL_DIR"
  if [ "$INSTALL_DIR" != "$(dirname "$installed_bin")" ] && [ -x "$installed_bin" ]; then
    install -m 755 "$installed_bin" "$INSTALL_DIR/zanno"
    ln -sf "$INSTALL_DIR/zanno" "$INSTALL_DIR/$ALIAS"
  else
    ln -sf "$installed_bin" "$INSTALL_DIR/$ALIAS"
  fi
  finish
  exit 0
fi

# Remote install: pick the matching prebuilt archive.
case "$(uname -s)" in
  Darwin) os="macos" ;;
  Linux) os="linux" ;;
  *) fail "unsupported operating system: $(uname -s)" ;;
esac
case "$(uname -m)" in
  x86_64 | amd64) arch="x86_64" ;;
  arm64 | aarch64) arch="arm64" ;;
  *) fail "unsupported architecture: $(uname -m)" ;;
esac

asset="zanno-$os-$arch"
if [ "$VERSION" = "latest" ]; then
  url="$BASE_URL/releases/latest/download/$asset.tar.gz"
else
  url="$BASE_URL/releases/download/$VERSION/$asset.tar.gz"
fi

tmp=$(mktemp -d "${TMPDIR:-/tmp}/zanno-install.XXXXXX")
trap 'rm -rf "$tmp"' EXIT HUP INT TERM

downloaded=0
if command -v curl >/dev/null 2>&1; then
  if curl -fSL --retry 3 -o "$tmp/archive.tar.gz" "$url" 2>/dev/null; then
    downloaded=1
  fi
elif command -v wget >/dev/null 2>&1; then
  if wget -q -O "$tmp/archive.tar.gz" "$url" 2>/dev/null; then
    downloaded=1
  fi
fi

if [ "$downloaded" -eq 1 ] && tar -xzf "$tmp/archive.tar.gz" -C "$tmp" 2>/dev/null &&
  [ -x "$tmp/zanno" ]; then
  mkdir -p "$INSTALL_DIR"
  install -m 755 "$tmp/zanno" "$INSTALL_DIR/zanno"
  ln -sf "$INSTALL_DIR/zanno" "$INSTALL_DIR/$ALIAS"
else
  say "No prebuilt binary for $os-$arch (or download failed).
Falling back to building from source with cargo..."
  command -v cargo >/dev/null 2>&1 ||
    fail "no prebuilt binary and cargo is not installed. Install Rust from https://rustup.rs"
  cargo install --git "https://github.com/$REPO.git" --force
  mkdir -p "$INSTALL_DIR"
  if [ -x "$CARGO_BIN/zanno" ]; then
    install -m 755 "$CARGO_BIN/zanno" "$INSTALL_DIR/zanno"
  fi
  ln -sf "$INSTALL_DIR/zanno" "$INSTALL_DIR/$ALIAS"
fi

finish
