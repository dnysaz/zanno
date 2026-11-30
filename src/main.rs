mod buffer;
mod clipboard;
mod color;
mod editor;
mod highlight;
mod theme;
mod update;

use editor::{Editor, Options};
use std::env;
use std::path::PathBuf;

const HELP: &str = "\
zanno — a tiny terminal-first editor with mouse selection and VSCode-like colors

USAGE:
    zanno [OPTIONS] [FILE]
    zn    [OPTIONS] [FILE]    (short alias)

OPTIONS:
    --no-mouse          Disable terminal mouse capture (useful over some SSH setups)
    --theme <NAME>      dark (default) or light
    update              Update zanno to the latest release
    -h, --help          Show this help
    -V, --version       Show version

ENVIRONMENT:
    ZANNO_COLOR        Override color depth: truecolor, 256, 16, none
    NO_COLOR            Disable colors entirely

KEYS:
    Ctrl/Cmd+S          Save (prompts for a name on new files)
    Ctrl/Cmd+O          Open file
    Ctrl/Cmd+N          New buffer
    Ctrl/Cmd+A          Select all
    Ctrl/Cmd+F          Find (live search in a modal)
    Ctrl/Cmd+H          Find and replace (in a modal)
    Ctrl/Cmd+C / V      Copy / paste
    Ctrl/Cmd+X          Cut
    Ctrl/Cmd+Z          Undo (Ctrl/Cmd+Shift+Z redo)
    Ctrl/Cmd+Q          Quit (press twice if unsaved)
    Click / drag        Place cursor / select text
    Scroll wheel        Scroll, or move between matches in the find modal
    PageUp / PageDown   Move a page up / down
    Shift+arrows        Extend selection
    F1                  Show help modal (with the MIT license)
    F2 / F3             Replace one / replace all in the find-replace modal

Terminal-native paste (the terminal's own Cmd/Ctrl+V) also works via bracketed paste.
The character count is shown at the bottom right of the status bar.
";

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut path = None;
    let mut mouse = true;
    let mut theme_name = "dark".to_string();
    let mut i = 0;

    if args.first().is_some_and(|arg| arg == "update" || arg == "--update") {
        if let Err(err) = update::run() {
            eprintln!("zanno: update failed: {err}");
            std::process::exit(1);
        }
        return;
    }

    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print!("{HELP}");
                return;
            }
            "-V" | "--version" => {
                println!("zanno {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--no-mouse" => mouse = false,
            "--theme" => {
                if i + 1 < args.len() {
                    i += 1;
                    theme_name = args[i].clone();
                } else {
                    eprintln!("zanno: --theme needs a value (dark or light)");
                    std::process::exit(2);
                }
            }
            arg if arg.starts_with("--theme=") => {
                theme_name = arg.trim_start_matches("--theme=").to_string();
            }
            arg if arg.starts_with('-') && arg != "-" => {
                eprintln!("zanno: unknown option {arg} (try --help)");
                std::process::exit(2);
            }
            arg => {
                if path.is_none() {
                    path = Some(PathBuf::from(arg));
                } else {
                    eprintln!("zanno: only one file at a time for now");
                    std::process::exit(2);
                }
            }
        }
        i += 1;
    }

    if theme_name != "dark" && theme_name != "light" {
        eprintln!("zanno: unknown theme '{theme_name}' (dark or light)");
        std::process::exit(2);
    }

    let options = Options {
        path,
        mouse,
        theme: theme_name,
    };

    match Editor::new(options).and_then(|mut editor| editor.run()) {
        Ok(()) => {}
        Err(err) => {
            eprintln!("zanno: {err}");
            std::process::exit(1);
        }
    }
}
