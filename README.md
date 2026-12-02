# zanno

A tiny, terminal-first text editor with mouse selection, clipboard support and
VSCode-like syntax colors. Think "nano, but with a mouse and colors".

Release binary on macOS is about **1.2 MB** (image decoders included) — no
Electron, no GUI toolkit, no runtime beyond the terminal.

## Features

- Click to place the cursor, drag to select, scroll wheel to scroll
- `Ctrl/Cmd+C`, `Ctrl/Cmd+V`, `Ctrl/Cmd+X`, `Ctrl/Cmd+A`
- Native clipboard on macOS / Windows / Linux, plus **OSC 52** fallback for SSH
- Terminal-native paste (bracketed paste) — the terminal's own `Cmd/Ctrl+V` just works
- VSCode Dark+/Light+ inspired colors for Rust, Python, JS/TS, Go, C/C++, Java,
  JSON, Markdown, shell, YAML, TOML, HTML/CSS, SQL, Ruby, Swift and Kotlin
- Find with live search and find-and-replace in modals, with match navigation by keyboard or wheel (F1 help is scrollable)
- Long lines wrap on whole words with a small right margin instead of being clipped
- `Ctrl/Cmd+Q` asks **Save changes? Y / N** when the buffer is modified
- Fullscreen image viewer for `jpg`, `png`, `gif`, `webp`, `bmp`, `tiff` and more, using native iTerm2/Kitty/Sixel graphics when available
- Character count on the right side of the status bar
- Line numbers, status bar, undo/redo, auto-indent, prompt-based open/save
- Shift+arrow selection, PageUp/PageDown, Ctrl+Home/End
- Automatic color-depth detection, with a 256-color fallback for older macOS Terminal.app
- Short `zn` alias — run `zn notes.txt` instead of `zanno notes.txt`
- Self-update: `zanno update` / `zn update` downloads the latest release in place
- No config file, no plugins, no dependencies at runtime other than the binary

## Install

### One-liner (macOS / Linux)

```bash
curl -fsSL https://dnysaz.github.io/zanno-web/install.sh | sh
```

This downloads the prebuilt binary for your OS/architecture from the latest
GitHub release and installs `zanno` plus the `zn` alias into `~/.cargo/bin`.
It also adds that directory to your shell profile, so new terminals can run
`zanno` without any manual `PATH` setup. If no prebuilt binary matches your
platform, it falls back to building from source with
`cargo install --git https://github.com/dnysaz/zanno`.

> **Using the same terminal right after installing?** The installer writes the
> new `PATH` into your shell profile, but the shell you launched it from has
> already read the old profile. Run `source ~/.bashrc` (zsh:
> `source ~/.zshrc`, fish: `source ~/.config/fish/conf.d/zanno.fish`), or open a
> new terminal. This is only needed once; later logins load the `PATH`
> automatically.

Useful overrides:

```bash
ZANNO_VERSION=v0.1.9 sh install.sh              # pin a version
ZANNO_INSTALL_DIR=/usr/local/bin sh install.sh  # change destination
ZANNO_NO_MODIFY_PATH=1 sh install.sh            # do not touch shell profiles
```

### One-liner (Windows PowerShell)

```powershell
irm https://dnysaz.github.io/zanno-web/install.ps1 | iex
```

The PowerShell one-liner adds the install directory to your user `PATH`
automatically. Set `$env:ZANNO_NO_MODIFY_PATH = "1"` before running it to skip
that step.

### From a local checkout

```bash
cd zanno
./install.sh        # or: .\install.ps1 on Windows
```

or directly:

```bash
cargo install --path . --force
```

Cargo puts the binary in `~/.cargo/bin`. The `install.sh` one-liner adds that
directory to your shell profile automatically; if you installed with
`cargo install` directly, add it to your `PATH` yourself.

### From source / custom target

```bash
cargo build --release
./target/release/zanno --help
```

Prebuilt archives for Linux x86_64, macOS arm64, macOS x86_64 and Windows x86_64 are attached
to every version tag by `.github/workflows/release.yml`. Each archive contains
both `zanno` and `zn`, and a `checksums.txt` file is published alongside them.
Browse or download them directly at
https://github.com/dnysaz/zanno/releases (latest: `v0.1.9`).

## Usage

```bash
zanno                     # empty buffer
zanno notes.txt           # open a file
zn notes.txt              # same thing, short alias
zn image.jpg              # view an image inline in the terminal
zanno --theme light       # VSCode Light+ palette
zanno --no-mouse          # disable mouse capture (some SSH setups)
zanno update              # update zanno to the latest release (also: zn update)
```

`zanno update` checks GitHub, downloads the matching prebuilt archive and
replaces the running binary (and the `zn` alias) in place. Restart zanno
afterwards to use the new version. `curl`/`wget` is needed on macOS/Linux.

`zn` is a symlink created by `install.sh` (or a copied `zn.exe` on Windows), so
both names run exactly the same binary.

## Keys

| Key | Action |
|---|---|
| `Ctrl/Cmd+S` | Save (asks for a name for new files) |
| `Ctrl/Cmd+O` | Open file |
| `Ctrl/Cmd+N` | New buffer |
| `Ctrl/Cmd+A` | Select all |
| `Ctrl/Cmd+F` | Find (live search, modal) |
| `Ctrl/Cmd+H` | Find and replace (modal) |
| `Ctrl/Cmd+C` / `Ctrl/Cmd+V` | Copy / paste |
| `Ctrl/Cmd+X` | Cut |
| `Ctrl/Cmd+Z` | Undo (`Ctrl/Cmd+Shift+Z` redo) |
| `Ctrl/Cmd+Q` | Quit (asks `Y` save / `N` discard / `Esc` cancel if unsaved) |
| `F1` | Show help modal (keys, MIT license, scrollable) |
| `F2` / `F3` | Replace one / replace all inside the find-replace modal |
| Click / drag / wheel | Cursor / selection / scrolling |
| `Shift+arrows` | Extend selection |
| `Esc` | Clear selection or cancel a prompt |

On macOS, zanno accepts both `Ctrl` and `Cmd` when the terminal forwards `Cmd`.
Terminal.app keeps `Cmd+C/V/X` for itself, so use `Ctrl` there (or a terminal
such as iTerm2/WezTerm that can forward the `Cmd` modifier).

## Find and replace

`Ctrl/Cmd+F` opens the Find modal; `Ctrl/Cmd+H` opens Find and Replace. If text is
selected when you open it, the selection becomes the initial search term.

- Type to search live. Every match is highlighted; the active one uses a brighter color.
- `Enter` or `Down` jumps to the next match, `Up` to the previous one.
- `Tab` switches between the Find and Replace fields; in Find-only mode it toggles
  case sensitivity.
- `Ctrl/Cmd+R` replaces the active match; `Ctrl/Cmd+Shift+R` replaces all matches.
  `F2` and `F3` do the same if modifier combinations are awkward in your terminal.
- The mouse wheel also moves between matches. `Esc` closes the modal.

The character count (including line breaks) is displayed at the bottom right of
the status bar.

## Notes

- Mouse capture is a **terminal feature**. It works in iTerm2, kitty, Alacritty,
  WezTerm and Windows Terminal. Some older terminals don't report drag events;
  use `--no-mouse` and Shift+arrows there.
- Copy uses the native clipboard first, then falls back to OSC 52, so copying
  from a remote SSH session still works in OSC-52-capable terminals.
- Pasting with the terminal's own `Cmd/Ctrl+V` is handled by bracketed paste
  and does not need clipboard access at all.
- Long lines are soft-wrapped on whole words with a two-column right margin;
  the file itself is not changed. Tabs, selection, mouse clicks and scrolling
  follow the wrapped rows. A word longer than the row is still split.
- Image files open in a fullscreen viewer. iTerm2, WezTerm, Kitty and Ghostty
  receive the decoded PNG directly; Sixel terminals get a quantized bitmap.
  Terminal.app and other text-only terminals fall back to colored half-block
  characters (`▀`), fitted to the window with dark bars; ordered dithering
  softens banding there. Press `1` for 1:1 (arrows or wheel pan) and `F` to fit
  again. Force a renderer with `ZANNO_IMAGE_PROTOCOL=iterm2|kitty|sixel|block`
  when detection is wrong.
- Older macOS Terminal.app builds accept RGB escapes but approximate them into a
  dark palette. zanno detects this and converts colors to 256-color values
  automatically. You can force a mode with `ZANNO_COLOR=truecolor|256|16|none`,
  or disable colors completely with `NO_COLOR=1`.

## License

MIT — see [LICENSE](LICENSE).
