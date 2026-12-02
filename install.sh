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
path_profiles=""
path_reload=""

say() { printf '%s\n' "$*"; }
fail() {
  printf 'zanno installer: %s\n' "$*" >&2
  exit 1
}

# Adds INSTALL_DIR to the user's shell startup files so new sessions find
# zanno without any manual PATH setup. Re-running the installer is safe: the
# block is only written once per profile. Set ZANNO_NO_MODIFY_PATH=1 to opt out.
add_path_file() {
  profile=$1
  if [ -f "$profile" ] && grep -Fqx "$path_marker" "$profile" 2>/dev/null; then
    path_profiles="$path_profiles $profile"
    return 0
  fi
  if {
    printf '\n%s\n' "$path_marker"
    printf 'case ":$PATH:" in\n'
    printf '  *":%s:"*) ;;\n' "$path_escaped"
    printf '  *) PATH="%s:$PATH" ;;\n' "$path_escaped"
    printf 'esac\n'
    printf 'export PATH\n'
  } >>"$profile" 2>/dev/null; then
    path_profiles="$path_profiles $profile"
  fi
  return 0
}

persist_path() {
  if [ "${ZANNO_NO_MODIFY_PATH:-}" = "1" ]; then
    say "PATH setup skipped (ZANNO_NO_MODIFY_PATH=1)"
    return 0
  fi
  [ -n "${HOME:-}" ] || return 0
  # These are already on the default PATH, so there is nothing to persist.
  case "$INSTALL_DIR" in
    /usr/local/bin | /usr/bin | /bin | /usr/sbin | /sbin) return 0 ;;
  esac

  path_marker="# zanno installer: PATH ($INSTALL_DIR)"
  path_escaped=$(printf '%s' "$INSTALL_DIR" |
    sed -e 's/\\/\\\\/g' -e 's/"/\\"/g' -e 's/\$/\\$/g' -e 's/`/\\`/g')
  path_profiles=""

  shell_name=$(basename "${SHELL:-sh}")
  case "$shell_name" in
    fish)
      fish_dir="$HOME/.config/fish/conf.d"
      if mkdir -p "$fish_dir" 2>/dev/null; then
        fish_file="$fish_dir/zanno.fish"
        if [ -f "$fish_file" ] && grep -Fqx "$path_marker" "$fish_file" 2>/dev/null; then
          path_profiles="$path_profiles $fish_file"
        elif {
          printf '%s\n' "$path_marker"
          printf 'fish_add_path -g "%s"\n' "$path_escaped"
        } >>"$fish_file" 2>/dev/null; then
          path_profiles="$path_profiles $fish_file"
        fi
      fi
      ;;
    zsh)
      add_path_file "$HOME/.zshrc"
      add_path_file "$HOME/.zprofile"
      ;;
    bash)
      add_path_file "$HOME/.bashrc"
      if [ -f "$HOME/.bash_profile" ]; then
        add_path_file "$HOME/.bash_profile"
      elif [ -f "$HOME/.bash_login" ]; then
        add_path_file "$HOME/.bash_login"
      else
        add_path_file "$HOME/.profile"
      fi
      ;;
    *)
      add_path_file "$HOME/.profile"
      ;;
  esac

  if [ -n "$path_profiles" ]; then
    case "$shell_name" in
      fish) path_reload="source \"$HOME/.config/fish/conf.d/zanno.fish\"" ;;
      zsh) path_reload="source ~/.zshrc" ;;
      bash) path_reload="source ~/.bashrc" ;;
      *) path_reload="source ~/.profile" ;;
    esac
  fi
  return 0
}

finish() {
  persist_path
  if [ -x "$INSTALL_DIR/zanno" ]; then
    ver=$("$INSTALL_DIR/zanno" --version 2>/dev/null || printf 'unknown')
    say "$ver installed to $INSTALL_DIR/zanno"
    say "Short alias: $INSTALL_DIR/$ALIAS"
  fi
  if [ -n "$path_reload" ]; then
    say "PATH updated in:$path_profiles"
    say "This terminal: run  $path_reload"
    say "Or open a new terminal. After that:  zanno --help   or   zn --help"
  else
    case ":$PATH:" in
      *":$INSTALL_DIR:"*) say "Run:  zanno --help   or   zn --help" ;;
      *) say "Run:  $INSTALL_DIR/zanno --help" ;;
    esac
  fi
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
