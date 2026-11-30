use crate::buffer::{Buffer, Pos, ordered};
use crate::clipboard::{self, CopyStatus};
use crate::highlight::{self, Kind};
use crate::theme::Theme;
use crossterm::cursor::MoveTo;
use crossterm::event::{
    self, EnableBracketedPaste, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton,
    MouseEvent, MouseEventKind,
};
use crossterm::style::{Print, ResetColor, SetBackgroundColor, SetForegroundColor};
use crossterm::terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{execute, queue};
use std::io::{self, Stdout, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const MESSAGE_SECONDS: u64 = 3;
const MAX_UNDO: usize = 200;
/// Blank columns kept on the right so wrapped text does not touch the edge.
const WRAP_MARGIN: usize = 2;

#[derive(Clone)]
struct Snapshot {
    lines: Vec<Vec<char>>,
    cursor: Pos,
    modified: bool,
}

#[derive(Clone, Copy)]
enum PromptAction {
    SaveAs,
    Open,
}

struct Prompt {
    label: String,
    input: String,
    action: PromptAction,
}

struct HelpModal {
    lines: Vec<String>,
    scroll: usize,
}

/// Syntax-highlight entry states for every line. Recomputing them scans the
/// whole file, so they are cached until the text, path or language changes.
struct HighlightCache {
    key: (Option<PathBuf>, String, u64),
    states: Vec<highlight::State>,
}

/// One screen row produced by a buffer line. Long lines are soft-wrapped at
/// the right edge instead of being clipped.
#[derive(Clone, Copy)]
struct VisualRow {
    y: usize,
    start: usize,
    end: usize,
}

/// Screen rows for the whole buffer plus the range of rows belonging to each
/// buffer line. Cached until the text or terminal width changes.
struct WrapModel {
    rows: Vec<VisualRow>,
    line_rows: Vec<(usize, usize)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FindField {
    Query,
    Replacement,
}

struct FindModal {
    query: String,
    replacement: String,
    field: FindField,
    replace_mode: bool,
    match_index: usize,
    case_sensitive: bool,
}

pub struct Options {
    pub path: Option<PathBuf>,
    pub mouse: bool,
    pub theme: String,
}

pub struct Editor {
    buffer: Buffer,
    cursor: Pos,
    selection: Option<(Pos, Pos)>,
    clipboard: String,
    top: usize,
    width: u16,
    height: u16,
    stdout: Stdout,
    message: Option<(String, Instant)>,
    prompt: Option<Prompt>,
    help: Option<HelpModal>,
    find: Option<FindModal>,
    highlight_cache: Option<HighlightCache>,
    wrap: WrapModel,
    wrap_key: (u64, u16),
    /// The last frame sent to the terminal, one byte string per screen row.
    frame_rows: Vec<Vec<u8>>,
    quit_confirm: bool,
    quit_after_save: bool,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    mouse: bool,
    tab_width: usize,
    theme: Theme,
    done: bool,
}

impl Editor {
    pub fn new(options: Options) -> io::Result<Self> {
        let (width, height) = terminal::size().unwrap_or((80, 24));
        let mut buffer = match &options.path {
            Some(path) => Buffer::open(path).unwrap_or_else(|err| {
                let mut b = Buffer::new();
                b.path = Some(path.clone());
                b.modified = true;
                b.language = highlight::language_for_path(Some(path));
                eprintln!("zanno: could not read {}: {err}", path.display());
                b
            }),
            None => Buffer::new(),
        };
        if options.path.is_some() {
            buffer.set_language(highlight::language_for_path(options.path.as_deref()));
        }
        let mut editor = Self {
            buffer,
            cursor: Pos::default(),
            selection: None,
            clipboard: String::new(),
            top: 0,
            width,
            height,
            stdout: io::stdout(),
            message: None,
            prompt: None,
            help: None,
            find: None,
            highlight_cache: None,
            wrap: WrapModel {
                rows: Vec::new(),
                line_rows: Vec::new(),
            },
            wrap_key: (u64::MAX, 0),
            frame_rows: Vec::new(),
            quit_confirm: false,
            quit_after_save: false,
            undo: Vec::new(),
            redo: Vec::new(),
            mouse: options.mouse,
            tab_width: 4,
            theme: Theme::named(&options.theme).adapted(crate::color::depth()),
            done: false,
        };
        editor.push_undo();
        Ok(editor)
    }

    pub fn run(&mut self) -> io::Result<()> {
        self.setup()?;
        let result = self.event_loop();
        self.teardown();
        result
    }

    fn setup(&mut self) -> io::Result<()> {
        terminal::enable_raw_mode()?;
        execute!(self.stdout, EnterAlternateScreen, EnableBracketedPaste)?;
        // Disable line wrapping so long lines clip instead of corrupting the layout.
        execute!(self.stdout, Print("\x1b[?7l"))?;
        if self.mouse {
            execute!(self.stdout, event::EnableMouseCapture)?;
        }
        execute!(self.stdout, Clear(ClearType::All), MoveTo(0, 0))?;
        Ok(())
    }

    fn teardown(&mut self) {
        if self.mouse {
            let _ = execute!(self.stdout, event::DisableMouseCapture);
        }
        let _ = execute!(
            self.stdout,
            Print("\x1b[?7h"),
            event::DisableBracketedPaste,
            LeaveAlternateScreen,
            ResetColor
        );
        let _ = terminal::disable_raw_mode();
    }

    fn event_loop(&mut self) -> io::Result<()> {
        self.render()?;
        while !self.done {
            if event::poll(Duration::from_millis(200))? {
                // A wheel tick arrives as a press+release pair, often in bursts.
                // Handle the whole burst and repaint once instead of once per
                // event; otherwise the same frame is cleared and redrawn twice.
                while !self.done && event::poll(Duration::ZERO)? {
                    let event = event::read()?;
                    self.handle_event(event)?;
                }
                if !self.done {
                    self.render()?;
                }
            } else if self
                .message
                .as_ref()
                .is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(MESSAGE_SECONDS))
            {
                self.message = None;
                self.render()?;
            }
        }
        Ok(())
    }

    fn handle_event(&mut self, event: Event) -> io::Result<()> {
        match event {
            Event::Key(key) => self.handle_key(key),
            Event::Mouse(mouse) => self.handle_mouse(mouse),
            Event::Paste(text) => {
                // Paste must go to the active modal, never to the document
                // behind it.
                if self.help.is_some() {
                    return Ok(());
                }
                if let Some(prompt) = self.prompt.as_mut() {
                    prompt.input.push_str(&text);
                    return Ok(());
                }
                let query_changed = if let Some(find) = self.find.as_mut() {
                    match find.field {
                        FindField::Query => {
                            find.query.push_str(&text);
                            true
                        }
                        FindField::Replacement => {
                            find.replacement.push_str(&text);
                            false
                        }
                    }
                } else {
                    self.insert_text(&text);
                    false
                };
                if query_changed {
                    self.on_query_changed();
                }
            }
            Event::Resize(w, h) => {
                self.width = w;
                self.height = h;
                self.scroll_to_cursor();
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }

        if self.help.is_some() {
            self.handle_help_key(key);
            return;
        }

        if self.prompt.is_some() {
            self.handle_prompt_key(key);
            return;
        }

        if self.find.is_some() {
            self.handle_find_key(key);
            return;
        }

        if self.quit_confirm {
            match key.code {
                KeyCode::Char('y' | 'Y') => {
                    self.quit_confirm = false;
                    self.save_and_quit();
                }
                KeyCode::Char('n' | 'N') => {
                    self.quit_confirm = false;
                    self.done = true;
                }
                KeyCode::Esc => {
                    self.quit_confirm = false;
                    self.set_message("Quit cancelled");
                }
                _ => {}
            }
            return;
        }

        let mods = key.modifiers;
        let command = mods.contains(KeyModifiers::CONTROL) || mods.contains(KeyModifiers::SUPER);

        if command {
            match key.code {
                KeyCode::Char(c) => {
                    let lower = c.to_ascii_lowercase();
                    match lower {
                        'a' => {
                            let last = self.buffer.lines.len() - 1;
                            let end = Pos::new(last, self.buffer.line_len(last));
                            self.selection = Some((Pos::new(0, 0), end));
                            self.cursor = end;
                            self.set_message("Selected all");
                        }
                        'c' => self.copy_selection(),
                        'x' => self.cut_selection(),
                        'v' => self.paste_clipboard(),
                        's' => self.save(),
                        'o' => self.start_prompt("Open: ", String::new(), PromptAction::Open),
                        'f' => self.open_find(false),
                        'h' => self.open_find(true),
                        'n' => {
                            self.buffer = Buffer::new();
                            self.buffer.set_language("text".to_string());
                            self.cursor = Pos::default();
                            self.top = 0;
                            self.selection = None;
                            self.find = None;
                            self.quit_confirm = false;
                            self.quit_after_save = false;
                            self.undo.clear();
                            self.redo.clear();
                            self.push_undo();
                            self.set_message("New buffer");
                        }
                        'q' => self.quit(),
                        'z' => {
                            if mods.contains(KeyModifiers::SHIFT) {
                                self.redo();
                            } else {
                                self.undo();
                            }
                        }
                        _ => {}
                    }
                    return;
                }
                KeyCode::Home => self.move_to(Pos::new(0, 0), false),
                KeyCode::End => {
                    let last = self.buffer.lines.len() - 1;
                    self.move_to(Pos::new(last, self.buffer.line_len(last)), false);
                }
                _ => {}
            }
            return;
        }

        match key.code {
            KeyCode::Char(c) => self.insert_text(&c.to_string()),
            KeyCode::Enter => {
                let indent = self.buffer.leading_whitespace(self.cursor.y);
                self.insert_text(&format!("\n{indent}"));
            }
            KeyCode::Tab => {
                let spaces = self.tab_width - (self.cursor.x % self.tab_width);
                self.insert_text(&" ".repeat(spaces));
            }
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete => self.delete_forward(),
            KeyCode::Left => self.move_horizontal(-1, mods.contains(KeyModifiers::SHIFT)),
            KeyCode::Right => self.move_horizontal(1, mods.contains(KeyModifiers::SHIFT)),
            KeyCode::Up => self.move_vertical(-1, mods.contains(KeyModifiers::SHIFT)),
            KeyCode::Down => self.move_vertical(1, mods.contains(KeyModifiers::SHIFT)),
            KeyCode::Home => self.move_to(
                Pos::new(self.cursor.y, 0),
                mods.contains(KeyModifiers::SHIFT),
            ),
            KeyCode::End => {
                let x = self.buffer.line_len(self.cursor.y);
                self.move_to(
                    Pos::new(self.cursor.y, x),
                    mods.contains(KeyModifiers::SHIFT),
                );
            }
            KeyCode::PageUp => self.move_vertical(-(self.view_height() as i32), false),
            KeyCode::PageDown => self.move_vertical(self.view_height() as i32, false),
            KeyCode::Esc => self.selection = None,
            KeyCode::F(1) => self.open_help(),
            _ => {}
        }
    }

    fn handle_prompt_key(&mut self, key: KeyEvent) {
        let Some(prompt) = self.prompt.as_mut() else {
            return;
        };
        match key.code {
            KeyCode::Char('v' | 'V')
                if key.modifiers.contains(KeyModifiers::CONTROL)
                    || key.modifiers.contains(KeyModifiers::SUPER) =>
            {
                let text = self.clipboard.clone();
                prompt.input.push_str(&text);
            }
            KeyCode::Char(c)
                if !key.modifiers.contains(KeyModifiers::CONTROL)
                    && !key.modifiers.contains(KeyModifiers::SUPER) =>
            {
                prompt.input.push(c);
            }
            KeyCode::Backspace => {
                prompt.input.pop();
            }
            KeyCode::Esc => {
                self.prompt = None;
                self.set_message("Cancelled");
            }
            KeyCode::Enter => {
                let prompt = self.prompt.take().unwrap();
                match prompt.action {
                    PromptAction::SaveAs => self.commit_save_as(prompt.input),
                    PromptAction::Open => self.commit_open(prompt.input),
                }
            }
            _ => {}
        }
    }

    fn handle_mouse(&mut self, mouse: MouseEvent) {
        if self.help.is_some() {
            let max = self.help_scroll_max();
            if let Some(help) = self.help.as_mut() {
                match mouse.kind {
                    MouseEventKind::ScrollDown => help.scroll = (help.scroll + 3).min(max),
                    MouseEventKind::ScrollUp => help.scroll = help.scroll.saturating_sub(3),
                    _ => {}
                }
            }
            return;
        }

        if self.find.is_some() {
            match mouse.kind {
                MouseEventKind::ScrollDown => self.find_next(),
                MouseEventKind::ScrollUp => self.find_prev(),
                _ => {}
            }
            return;
        }

        self.ensure_wrap();
        let pos = self.screen_to_pos(mouse.column, mouse.row);
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.selection = Some((pos, pos));
                self.cursor = pos;
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                let anchor = self.selection.map(|(a, _)| a).unwrap_or(pos);
                self.selection = Some((anchor, pos));
                self.cursor = pos;
                self.scroll_to_cursor();
            }
            MouseEventKind::Up(MouseButton::Left) => {
                self.cursor = pos;
                self.scroll_to_cursor();
            }
            MouseEventKind::ScrollDown => {
                let max_top = self.wrap.rows.len().saturating_sub(self.view_height());
                self.top = (self.top + 3).min(max_top);
            }
            MouseEventKind::ScrollUp => {
                self.top = self.top.saturating_sub(3);
            }
            _ => {}
        }
    }

    // --- editing ---------------------------------------------------------

    fn push_undo(&mut self) {
        self.undo.push(Snapshot {
            lines: self.buffer.lines.clone(),
            cursor: self.cursor,
            modified: self.buffer.modified,
        });
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.buffer.set_lines(snapshot.lines);
        self.cursor = self.buffer.clamp(snapshot.cursor);
        self.buffer.modified = snapshot.modified;
        self.selection = None;
        self.scroll_to_cursor();
    }

    fn undo(&mut self) {
        let Some(snapshot) = self.undo.pop() else {
            self.set_message("Nothing to undo");
            return;
        };
        self.redo.push(Snapshot {
            lines: self.buffer.lines.clone(),
            cursor: self.cursor,
            modified: self.buffer.modified,
        });
        self.restore(snapshot);
        self.set_message("Undo");
    }

    fn redo(&mut self) {
        let Some(snapshot) = self.redo.pop() else {
            self.set_message("Nothing to redo");
            return;
        };
        self.undo.push(Snapshot {
            lines: self.buffer.lines.clone(),
            cursor: self.cursor,
            modified: self.buffer.modified,
        });
        self.restore(snapshot);
        self.set_message("Redo");
    }

    fn insert_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.push_undo();
        let start = if let Some((a, b)) = self.selection {
            let (a, b) = ordered(a, b);
            self.buffer.delete_range(a, b)
        } else {
            self.cursor
        };
        self.selection = None;
        self.cursor = self.buffer.insert_str(start, text);
        self.scroll_to_cursor();
    }

    fn delete_selected_or(&mut self, range: Option<(Pos, Pos)>) {
        self.push_undo();
        let pos = match range {
            Some((a, b)) => self.buffer.delete_range(a, b),
            None => return,
        };
        self.selection = None;
        self.cursor = self.buffer.clamp(pos);
        self.scroll_to_cursor();
    }

    fn backspace(&mut self) {
        if let Some(sel) = self.selection {
            self.delete_selected_or(Some(ordered(sel.0, sel.1)));
            return;
        }
        let y = self.cursor.y;
        let x = self.cursor.x;
        if x > 0 {
            self.delete_selected_or(Some((Pos::new(y, x - 1), Pos::new(y, x))));
        } else if y > 0 {
            let prev_len = self.buffer.line_len(y - 1);
            self.delete_selected_or(Some((Pos::new(y - 1, prev_len), Pos::new(y, 0))));
        }
    }

    fn delete_forward(&mut self) {
        if let Some(sel) = self.selection {
            self.delete_selected_or(Some(ordered(sel.0, sel.1)));
            return;
        }
        let y = self.cursor.y;
        let x = self.cursor.x;
        if x < self.buffer.line_len(y) {
            self.delete_selected_or(Some((Pos::new(y, x), Pos::new(y, x + 1))));
        } else if y + 1 < self.buffer.lines.len() {
            self.delete_selected_or(Some((Pos::new(y, x), Pos::new(y + 1, 0))));
        }
    }

    fn copy_selection(&mut self) {
        let range = match self.selection {
            Some((a, b)) => ordered(a, b),
            None => {
                let y = self.cursor.y;
                (Pos::new(y, 0), Pos::new(y, self.buffer.line_len(y)))
            }
        };
        let text = self.buffer.text_between(range.0, range.1);
        self.clipboard = text.clone();
        match clipboard::copy(&text) {
            CopyStatus::Native => self.set_message("Copied to clipboard"),
            CopyStatus::Osc52 => self.set_message("Copied (OSC 52 — works over SSH)"),
        }
    }

    fn cut_selection(&mut self) {
        let range = match self.selection {
            Some((a, b)) => ordered(a, b),
            None => {
                let y = self.cursor.y;
                if y + 1 < self.buffer.lines.len() {
                    (Pos::new(y, 0), Pos::new(y + 1, 0))
                } else {
                    (Pos::new(y, 0), Pos::new(y, self.buffer.line_len(y)))
                }
            }
        };
        let text = self.buffer.text_between(range.0, range.1);
        self.clipboard = text.clone();
        let _ = clipboard::copy(&text);
        self.delete_selected_or(Some(range));
        self.set_message("Cut");
    }

    fn paste_clipboard(&mut self) {
        let text = clipboard::paste()
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| self.clipboard.clone());
        if text.is_empty() {
            self.set_message("Clipboard empty — paste with the terminal's Cmd/Ctrl+V");
            return;
        }
        self.insert_text(&text);
        self.set_message("Pasted");
    }

    fn save(&mut self) {
        if self.buffer.path.is_none() {
            self.start_prompt("Save as: ", String::new(), PromptAction::SaveAs);
            return;
        }
        match self.buffer.save() {
            Ok(()) => {
                self.set_message(&format!("Saved {}", self.buffer.display_name()));
                if self.quit_after_save {
                    self.done = true;
                }
            }
            Err(err) => {
                self.set_message(&format!("Save failed: {err}"));
                self.quit_after_save = false;
            }
        }
    }

    fn commit_save_as(&mut self, input: String) {
        let path = input.trim();
        if path.is_empty() {
            self.quit_after_save = false;
            self.set_message("Save cancelled");
            return;
        }
        let path = PathBuf::from(path);
        self.buffer
            .set_language(highlight::language_for_path(Some(&path)));
        match self.buffer.save_as(path) {
            Ok(()) => {
                self.set_message("Saved");
                if self.quit_after_save {
                    self.done = true;
                }
            }
            Err(err) => {
                self.set_message(&format!("Save failed: {err}"));
                self.quit_after_save = false;
            }
        }
    }

    fn commit_open(&mut self, input: String) {
        let path = input.trim();
        if path.is_empty() {
            self.set_message("Open cancelled");
            return;
        }
        let path = PathBuf::from(path);
        match Buffer::open(&path) {
            Ok(buffer) => {
                let mut buffer = buffer;
                buffer.set_language(highlight::language_for_path(Some(&path)));
                self.buffer = buffer;
                self.cursor = Pos::default();
                self.top = 0;
                self.selection = None;
                self.find = None;
                self.quit_confirm = false;
                self.quit_after_save = false;
                self.undo.clear();
                self.redo.clear();
                self.push_undo();
                self.set_message(&format!("Opened {}", self.buffer.display_name()));
            }
            Err(err) => self.set_message(&format!("Open failed: {err}")),
        }
    }

    fn start_prompt(&mut self, label: &str, input: String, action: PromptAction) {
        self.prompt = Some(Prompt {
            label: label.to_string(),
            input,
            action,
        });
    }

    fn quit(&mut self) {
        if self.buffer.modified {
            self.quit_confirm = true;
            return;
        }
        self.done = true;
    }

    fn save_and_quit(&mut self) {
        self.quit_after_save = true;
        if self.buffer.path.is_none() {
            self.start_prompt("Save as: ", String::new(), PromptAction::SaveAs);
            return;
        }
        self.save();
    }

    fn open_help(&mut self) {
        if self.help.is_none() {
            self.help = Some(HelpModal {
                lines: help_lines(),
                scroll: 0,
            });
        }
    }

    fn help_content_rows(&self) -> usize {
        let height = self.height as usize;
        height.saturating_sub(4).min(26).max(8).saturating_sub(2)
    }

    fn help_scroll_max(&self) -> usize {
        let width = self.width as usize;
        let modal_w = width.saturating_sub(6).min(84).max(30);
        let inner_w = modal_w.saturating_sub(4);
        let wrapped = self
            .help
            .as_ref()
            .map(|help| wrap_lines(&help.lines, inner_w))
            .unwrap_or_default();
        wrapped.len().saturating_sub(self.help_content_rows())
    }

    fn handle_help_key(&mut self, key: KeyEvent) {
        let max = self.help_scroll_max();
        let page = self.help_content_rows();
        match key.code {
            KeyCode::Esc | KeyCode::F(1) => {
                self.help = None;
            }
            KeyCode::Up => {
                if let Some(help) = self.help.as_mut() {
                    help.scroll = help.scroll.saturating_sub(1);
                }
            }
            KeyCode::Down => {
                if let Some(help) = self.help.as_mut() {
                    help.scroll = (help.scroll + 1).min(max);
                }
            }
            KeyCode::PageUp => {
                if let Some(help) = self.help.as_mut() {
                    help.scroll = help.scroll.saturating_sub(page);
                }
            }
            KeyCode::PageDown => {
                if let Some(help) = self.help.as_mut() {
                    help.scroll = (help.scroll + page).min(max);
                }
            }
            KeyCode::Home => {
                if let Some(help) = self.help.as_mut() {
                    help.scroll = 0;
                }
            }
            KeyCode::End => {
                if let Some(help) = self.help.as_mut() {
                    help.scroll = max;
                }
            }
            _ => {}
        }
    }

    fn open_find(&mut self, replace_mode: bool) {
        let query = self
            .selection
            .map(|(a, b)| {
                let (a, b) = ordered(a, b);
                self.buffer.text_between(a, b)
            })
            .unwrap_or_default();
        self.help = None;
        self.prompt = None;
        self.find = Some(FindModal {
            query,
            replacement: String::new(),
            field: FindField::Query,
            replace_mode,
            match_index: 0,
            case_sensitive: false,
        });
        self.focus_current_match();
    }

    fn find_matches(&self) -> Vec<(Pos, Pos)> {
        let Some(find) = &self.find else {
            return Vec::new();
        };
        if find.query.is_empty() {
            return Vec::new();
        }
        collect_matches(&self.buffer.lines, &find.query, find.case_sensitive)
    }

    fn on_query_changed(&mut self) {
        if let Some(find) = self.find.as_mut() {
            find.match_index = 0;
        }
        self.focus_current_match();
    }

    fn focus_current_match(&mut self) {
        let matches = self.find_matches();
        if matches.is_empty() {
            return;
        }
        let index = self
            .find
            .as_ref()
            .map(|find| find.match_index)
            .unwrap_or(0)
            .min(matches.len() - 1);
        let (start, end) = matches[index];
        self.cursor = end;
        self.selection = None;
        self.top = self.top.min(start.y);
        self.scroll_to_cursor();
    }

    fn find_next(&mut self) {
        let count = self.find_matches().len();
        if count == 0 {
            return;
        }
        if let Some(find) = self.find.as_mut() {
            find.match_index = (find.match_index + 1) % count;
        }
        self.focus_current_match();
    }

    fn find_prev(&mut self) {
        let count = self.find_matches().len();
        if count == 0 {
            return;
        }
        if let Some(find) = self.find.as_mut() {
            find.match_index = (find.match_index + count - 1) % count;
        }
        self.focus_current_match();
    }

    fn handle_find_key(&mut self, key: KeyEvent) {
        let mods = key.modifiers;
        let command = mods.contains(KeyModifiers::CONTROL) || mods.contains(KeyModifiers::SUPER);

        if command {
            if let KeyCode::Char(c) = key.code {
                match c.to_ascii_lowercase() {
                    'r' => {
                        if mods.contains(KeyModifiers::SHIFT) {
                            self.replace_all();
                        } else {
                            self.replace_one();
                        }
                    }
                    'v' => {
                        let text = self.clipboard.clone();
                        let query_changed = if let Some(find) = self.find.as_mut() {
                            match find.field {
                                FindField::Query => {
                                    find.query.push_str(&text);
                                    true
                                }
                                FindField::Replacement => {
                                    find.replacement.push_str(&text);
                                    false
                                }
                            }
                        } else {
                            false
                        };
                        if query_changed {
                            self.on_query_changed();
                        }
                    }
                    _ => {}
                }
            }
            return;
        }

        match key.code {
            KeyCode::Esc => {
                self.find = None;
                self.set_message("Find closed");
            }
            KeyCode::Enter | KeyCode::Down => self.find_next(),
            KeyCode::Up => self.find_prev(),
            KeyCode::Tab => {
                let reset = {
                    let find = self.find.as_mut().unwrap();
                    if find.replace_mode {
                        find.field = match find.field {
                            FindField::Query => FindField::Replacement,
                            FindField::Replacement => FindField::Query,
                        };
                        false
                    } else {
                        find.case_sensitive = !find.case_sensitive;
                        true
                    }
                };
                if reset {
                    self.on_query_changed();
                }
            }
            KeyCode::F(2) => self.replace_one(),
            KeyCode::F(3) => self.replace_all(),
            KeyCode::Backspace => {
                let changed = match self.find.as_mut() {
                    Some(find) => match find.field {
                        FindField::Query => {
                            find.query.pop();
                            true
                        }
                        FindField::Replacement => {
                            find.replacement.pop();
                            false
                        }
                    },
                    None => false,
                };
                if changed {
                    self.on_query_changed();
                }
            }
            KeyCode::Char(c) => {
                let changed = match self.find.as_mut() {
                    Some(find) => match find.field {
                        FindField::Query => {
                            find.query.push(c);
                            true
                        }
                        FindField::Replacement => {
                            find.replacement.push(c);
                            false
                        }
                    },
                    None => false,
                };
                if changed {
                    self.on_query_changed();
                }
            }
            _ => {}
        }
    }

    fn replace_one(&mut self) {
        let Some((start, end, replacement)) = (|| {
            let find = self.find.as_ref()?;
            if !find.replace_mode || find.query.is_empty() {
                return None;
            }
            let matches = self.find_matches();
            let index = find.match_index.min(matches.len().saturating_sub(1));
            let (start, end) = *matches.get(index)?;
            Some((start, end, find.replacement.clone()))
        })() else {
            return;
        };
        self.push_undo();
        self.buffer.delete_range(start, end);
        self.cursor = self.buffer.insert_str(start, &replacement);
        self.selection = None;
        self.scroll_to_cursor();
        self.focus_current_match();
        self.set_message("Replaced 1 match");
    }

    fn replace_all(&mut self) {
        let Some(replacement) = (|| {
            let find = self.find.as_ref()?;
            if !find.replace_mode || find.query.is_empty() {
                return None;
            }
            Some(find.replacement.clone())
        })() else {
            return;
        };
        let matches = self.find_matches();
        if matches.is_empty() {
            self.set_message("No matches to replace");
            return;
        }
        let count = matches.len();
        self.push_undo();
        for (start, end) in matches.into_iter().rev() {
            self.buffer.delete_range(start, end);
            self.buffer.insert_str(start, &replacement);
        }
        self.cursor = Pos::new(0, 0);
        self.top = 0;
        self.selection = None;
        if let Some(find) = self.find.as_mut() {
            find.match_index = 0;
        }
        self.scroll_to_cursor();
        self.set_message(&format!("Replaced {count} matches"));
    }

    // --- movement --------------------------------------------------------

    fn selection_anchor(&self) -> Pos {
        self.selection.map(|(a, _)| a).unwrap_or(self.cursor)
    }

    fn move_to(&mut self, pos: Pos, extend: bool) {
        let pos = self.buffer.clamp(pos);
        if extend {
            let anchor = self.selection_anchor();
            self.selection = Some((anchor, pos));
        } else {
            self.selection = None;
        }
        self.cursor = pos;
        self.scroll_to_cursor();
    }

    fn move_horizontal(&mut self, delta: i32, extend: bool) {
        let x = if delta < 0 {
            self.cursor.x.saturating_sub(1)
        } else {
            (self.cursor.x + 1).min(self.buffer.line_len(self.cursor.y))
        };
        self.move_to(Pos::new(self.cursor.y, x), extend);
    }

    fn ensure_wrap(&mut self) {
        let key = (self.buffer.revision, self.width);
        if self.wrap_key == key {
            return;
        }
        let gutter = self.gutter_width();
        self.wrap = build_wrap(
            &self.buffer.lines,
            self.width,
            self.tab_width,
            gutter,
            WRAP_MARGIN,
        );
        self.wrap_key = key;
    }

    fn move_vertical(&mut self, delta: i32, extend: bool) {
        self.ensure_wrap();
        let (row, col) = self.pos_to_screen(self.cursor);
        let target = if delta < 0 {
            row.saturating_sub(delta.unsigned_abs() as usize)
        } else {
            (row + delta as usize).min(self.wrap.rows.len().saturating_sub(1))
        };
        let pos = self.doc_row_to_pos(col, target);
        self.move_to(pos, extend);
    }

    fn scroll_to_cursor(&mut self) {
        self.ensure_wrap();
        let view = self.view_height();
        let (row, _) = self.pos_to_screen(self.cursor);
        if row < self.top {
            self.top = row;
        } else if row >= self.top + view {
            self.top = row + 1 - view;
        }
    }

    fn view_height(&self) -> usize {
        self.height.saturating_sub(2).max(1) as usize
    }

    /// Screen row and column occupied by a buffer position.
    fn pos_to_screen(&self, pos: Pos) -> (usize, usize) {
        let fallback = (0usize, self.gutter_width());
        let Some(&(first, count)) = self.wrap.line_rows.get(pos.y) else {
            return fallback;
        };
        let last = first + count.saturating_sub(1);
        let index = (first..=last)
            .find(|&row| pos.x < self.wrap.rows[row].end || row == last)
            .unwrap_or(last);
        let visual = self.wrap.rows[index];
        let line = &self.buffer.lines[visual.y];
        let mut col = 0usize;
        for &ch in &line[visual.start..pos.x.min(visual.end)] {
            col += char_width(ch, col, self.tab_width);
        }
        (index, self.gutter_width() + col)
    }

    fn doc_row_to_pos(&self, col: usize, doc_row: usize) -> Pos {
        let Some(visual) = self.wrap.rows.get(doc_row) else {
            return self.cursor;
        };
        let target = col.saturating_sub(self.gutter_width());
        let line = &self.buffer.lines[visual.y];
        Pos::new(
            visual.y,
            char_index_in_range(line, visual.start, visual.end, target, self.tab_width),
        )
    }

    fn screen_to_pos(&self, column: u16, row: u16) -> Pos {
        self.doc_row_to_pos(column as usize, self.top + row as usize)
    }

    fn gutter_width(&self) -> usize {
        self.buffer.lines.len().to_string().len() + 3
    }

    fn set_message(&mut self, message: &str) {
        self.message = Some((
            truncate(message, self.width.saturating_sub(2) as usize),
            Instant::now(),
        ));
    }

    // --- rendering -------------------------------------------------------

    fn render(&mut self) -> io::Result<()> {
        let (width, height) = terminal::size().unwrap_or((self.width, self.height));
        let resized = width != self.width || height != self.height;
        self.width = width;
        self.height = height;
        self.ensure_wrap();

        let key = (
            self.buffer.path.clone(),
            self.buffer.language.clone(),
            self.buffer.revision,
        );
        if self
            .highlight_cache
            .as_ref()
            .is_none_or(|cache| cache.key != key)
        {
            let states = highlight::entering_states(&self.buffer.lines, &self.buffer.language);
            self.highlight_cache = Some(HighlightCache { key, states });
        }
        let states = &self.highlight_cache.as_ref().unwrap().states;

        let lines = &self.buffer.lines;
        let lang = self.buffer.language.clone();
        let selection = self.selection.map(|(a, b)| ordered(a, b));
        let find = self.find.as_ref();
        let matches = match find {
            Some(find) if !find.query.is_empty() => {
                collect_matches(lines, &find.query, find.case_sensitive)
            }
            _ => Vec::new(),
        };
        let current_match = find.map(|find| find.match_index).unwrap_or(0);
        let cursor = self.cursor;
        let top = self.top;
        let gutter = self.gutter_width();
        let digits = lines.len().to_string().len();
        let view_height = self.view_height();
        let tab_width = self.tab_width;
        let theme = self.theme;
        // Build one byte string per screen row. Only rows that actually change
        // are sent to the terminal; clearing the whole screen on every frame is
        // what makes scrolling flicker in some terminals.
        let mut rows: Vec<Vec<u8>> = Vec::with_capacity(height as usize);
        for row in 0..view_height {
            let mut out = Vec::new();
            queue!(
                out,
                MoveTo(0, row as u16),
                SetForegroundColor(theme.line_number),
                SetBackgroundColor(theme.bg)
            )?;

            let doc_row = top + row;
            let mut used = 0usize;
            if let Some(visual) = self.wrap.rows.get(doc_row) {
                let y = visual.y;
                if visual.start == 0 {
                    queue!(out, Print(format!("{:>width$} │ ", y + 1, width = digits)))?;
                } else {
                    queue!(out, Print(" ".repeat(digits + 3)))?;
                }
                used = gutter;

                let chars = &lines[y];
                let text: String = chars.iter().collect();
                let spans = highlight::spans(&text, &lang, &mut states[y].clone());
                let kinds = kinds_for_line(&spans, chars.len());
                let selected_range = selection_range(selection, y, chars.len());

                // 0 = normal, 1 = find result, 2 = active find result, 3 = selection.
                let mut flags = vec![0u8; chars.len()];
                if let Some((start, end)) = selected_range {
                    for flag in flags[start.min(chars.len())..end.min(chars.len())].iter_mut() {
                        *flag = 3;
                    }
                }
                for (index, (start, end)) in matches.iter().enumerate() {
                    if start.y != y {
                        continue;
                    }
                    let flag = if index == current_match { 2 } else { 1 };
                    let from = start.x.min(chars.len());
                    let to = end.x.min(chars.len());
                    for value in flags[from..to].iter_mut() {
                        *value = (*value).max(flag);
                    }
                }

                let mut segment = String::new();
                let mut segment_kind = Kind::Plain;
                let mut segment_flag = 0u8;
                let mut col = 0usize;
                for i in visual.start..visual.end {
                    let ch = chars[i];
                    let kind = kinds[i];
                    let flag = flags[i];
                    if segment.is_empty() {
                        segment_kind = kind;
                        segment_flag = flag;
                    } else if kind != segment_kind || flag != segment_flag {
                        write_segment(&mut out, &segment, segment_kind, segment_flag, theme)?;
                        segment.clear();
                        segment_kind = kind;
                        segment_flag = flag;
                    }
                    let ch_width = char_width(ch, col, tab_width);
                    if ch == '\t' {
                        segment.push_str(&" ".repeat(ch_width));
                    } else {
                        segment.push(ch);
                    }
                    col += ch_width;
                }
                if !segment.is_empty() {
                    write_segment(&mut out, &segment, segment_kind, segment_flag, theme)?;
                }
                used += col;
            }

            // Erase anything left over from a previously longer line.
            let pad = (width as usize).saturating_sub(used);
            queue!(
                out,
                SetForegroundColor(theme.fg),
                SetBackgroundColor(theme.bg),
                Print(" ".repeat(pad)),
                ResetColor
            )?;
            rows.push(out);
        }

        // Message / prompt line.
        let message_row = height.saturating_sub(2);
        let message_text = match &self.prompt {
            Some(prompt) => format!("{}{}▌", prompt.label, prompt.input),
            None => match &self.message {
                Some((message, _)) => format!(" {message}"),
                None => " Ctrl+S save · Ctrl+O open · Ctrl+A all · Ctrl+C/V copy/paste · Ctrl+Q quit · F1 help".to_string(),
            },
        };
        let mut out = Vec::new();
        queue!(
            out,
            MoveTo(0, message_row),
            SetBackgroundColor(theme.message_bg),
            SetForegroundColor(theme.message_fg),
            Print(" ".repeat(width as usize))
        )?;
        queue!(
            out,
            MoveTo(0, message_row),
            Print(truncate(&message_text, width.saturating_sub(1) as usize)),
            ResetColor
        )?;
        rows.push(out);

        // Status bar.
        let status_row = height.saturating_sub(1);
        let modified = if self.buffer.modified { " ●" } else { "" };
        let left = format!(
            " ZANNO  {}{}  [{}]  Ln {}, Col {}{}  |  mouse {}  |  theme {}",
            self.buffer.display_name(),
            modified,
            self.buffer.language,
            cursor.y + 1,
            cursor.x + 1,
            if selection.is_some() { "  SEL" } else { "" },
            if self.mouse { "on" } else { "off" },
            theme.name,
        );
        let total_chars = lines.iter().map(|line| line.len()).sum::<usize>()
            + lines.len().saturating_sub(1)
            + usize::from(self.buffer.trailing_newline);
        let right = format!("Chars: {} ", total_chars);
        let gap = (width as usize)
            .saturating_sub(display_width(&left, tab_width) + display_width(&right, tab_width));
        let status = format!("{left}{}{right}", " ".repeat(gap));
        let mut out = Vec::new();
        queue!(
            out,
            MoveTo(0, status_row),
            SetBackgroundColor(theme.status_bg),
            SetForegroundColor(theme.status_fg),
            Print(truncate(&status, width as usize)),
            ResetColor
        )?;
        rows.push(out);

        // Only repaint rows that differ. A modal covers arbitrary rows, so it
        // still uses the full-clear path and invalidates the cache afterwards.
        let full_redraw = resized
            || self.frame_rows.is_empty()
            || self.frame_rows.len() != rows.len()
            || self.help.is_some()
            || self.find.is_some()
            || self.quit_confirm;
        let mut frame = Vec::new();
        if full_redraw {
            queue!(
                frame,
                MoveTo(0, 0),
                SetBackgroundColor(theme.bg),
                SetForegroundColor(theme.fg),
                Clear(ClearType::All)
            )?;
            for row in &rows {
                frame.extend_from_slice(row);
            }
        } else {
            for (i, row) in rows.iter().enumerate() {
                if self.frame_rows[i] != *row {
                    frame.extend_from_slice(row);
                }
            }
        }

        if let Some(help) = &self.help {
            render_help(&mut frame, help, theme, width, height)?;
            queue!(frame, MoveTo(0, height.saturating_sub(1)), ResetColor)?;
            self.frame_rows.clear();
        } else if let Some(find) = &self.find {
            render_find(&mut frame, find, theme, width, height, matches.len())?;
            queue!(frame, MoveTo(0, height.saturating_sub(1)), ResetColor)?;
            self.frame_rows.clear();
        } else if self.quit_confirm {
            render_confirm(&mut frame, theme, width, height)?;
            queue!(frame, MoveTo(0, height.saturating_sub(1)), ResetColor)?;
            self.frame_rows.clear();
        } else {
            // Real cursor position is deliberately not part of the cached rows.
            let (cursor_doc_row, cursor_col) = self.pos_to_screen(cursor);
            let cursor_row = cursor_doc_row
                .saturating_sub(top)
                .min(view_height.saturating_sub(1));
            queue!(
                frame,
                MoveTo(
                    cursor_col.min(width.saturating_sub(1) as usize) as u16,
                    cursor_row as u16
                ),
                ResetColor
            )?;
            self.frame_rows = rows;
        }

        self.stdout.write_all(&frame)?;
        self.stdout.flush()
    }
}

fn render_confirm(
    stdout: &mut impl Write,
    theme: Theme,
    width: u16,
    height: u16,
) -> io::Result<()> {
    let inner = (width as usize).saturating_sub(6).min(40).max(16);
    let title = " Save changes? ";
    let left = 2usize.min(inner.saturating_sub(title.len() + 1));
    let right = inner.saturating_sub(title.len() + left);
    let mut lines = vec![format!(
        "+{}{}{}+",
        "-".repeat(left),
        title,
        "-".repeat(right)
    )];
    for text in ["Unsaved changes", "Y save   N discard   Esc cancel"] {
        let text: String = text.chars().take(inner).collect();
        lines.push(format!(
            "|{}{}|",
            text,
            " ".repeat(inner.saturating_sub(text.len()))
        ));
    }
    lines.push(format!("+{}+", "-".repeat(inner)));
    let x0 = (width as usize).saturating_sub(inner + 2) / 2;
    let y0 = (height as usize).saturating_sub(lines.len()) / 2;
    queue!(
        stdout,
        SetBackgroundColor(theme.message_bg),
        SetForegroundColor(theme.message_fg)
    )?;
    for (i, line) in lines.iter().enumerate() {
        if y0 + i >= height as usize {
            break;
        }
        queue!(
            stdout,
            MoveTo(x0 as u16, (y0 + i) as u16),
            Print(line.clone())
        )?;
    }
    queue!(stdout, ResetColor)?;
    Ok(())
}

fn render_help(
    stdout: &mut impl Write,
    help: &HelpModal,
    theme: Theme,
    width: u16,
    height: u16,
) -> io::Result<()> {
    let modal_w = (width as usize).saturating_sub(6).min(84).max(30);
    let modal_h = (height as usize).saturating_sub(4).min(26).max(8);
    let x0 = (width as usize).saturating_sub(modal_w) / 2;
    let y0 = (height as usize).saturating_sub(modal_h) / 2;
    let inner_w = modal_w.saturating_sub(4);
    let content_rows = modal_h.saturating_sub(2);
    let wrapped = wrap_lines(&help.lines, inner_w);
    let max_scroll = wrapped.len().saturating_sub(content_rows);
    let scroll = help.scroll.min(max_scroll);

    for row in 0..modal_h {
        let y = y0 + row;
        queue!(
            stdout,
            MoveTo(x0 as u16, y as u16),
            SetBackgroundColor(theme.bg),
            SetForegroundColor(theme.fg),
            Print(" ".repeat(modal_w))
        )?;
    }

    let title = " ZANNO HELP ";
    let dashes = modal_w.saturating_sub(2 + title.len());
    let left = dashes / 2;
    let right = dashes - left;
    let top = format!("+{}{}{}+", "-".repeat(left), title, "-".repeat(right));
    queue!(
        stdout,
        MoveTo(x0 as u16, y0 as u16),
        SetForegroundColor(theme.keyword),
        SetBackgroundColor(theme.bg),
        Print(top)
    )?;

    for row in 0..content_rows {
        let text = wrapped
            .get(scroll + row)
            .map(String::as_str)
            .unwrap_or_default();
        queue!(
            stdout,
            MoveTo((x0 + 1) as u16, (y0 + 1 + row) as u16),
            SetForegroundColor(theme.fg),
            SetBackgroundColor(theme.bg),
            Print(format!(
                "  {:<width$}",
                truncate(text, inner_w),
                width = inner_w
            ))
        )?;
    }

    let footer = format!(
        " Esc/F1 close | Up/Down/PgUp/PgDn scroll | {}/{} ",
        scroll.saturating_add(1).min(wrapped.len().max(1)),
        max_scroll.saturating_add(1)
    );
    let footer = truncate(&footer, modal_w.saturating_sub(2));
    let bottom_tail = modal_w.saturating_sub(2 + footer.chars().count());
    let bottom = format!("+{}+{}+", "-".repeat(bottom_tail), footer);
    queue!(
        stdout,
        MoveTo(x0 as u16, (y0 + modal_h - 1) as u16),
        SetForegroundColor(theme.keyword),
        SetBackgroundColor(theme.bg),
        Print(bottom)
    )?;
    queue!(stdout, ResetColor)?;
    Ok(())
}

fn render_find(
    stdout: &mut impl Write,
    find: &FindModal,
    theme: Theme,
    width: u16,
    height: u16,
    total_matches: usize,
) -> io::Result<()> {
    let modal_w = (width as usize).saturating_sub(6).min(72).max(30);
    let max_h = (height as usize).saturating_sub(2);
    let modal_h = (if find.replace_mode { 8 } else { 6 }).min(max_h).max(2);
    let y0 = 1usize.min((height as usize).saturating_sub(modal_h + 1));
    let x0 = (width as usize).saturating_sub(modal_w) / 2;
    let inner = modal_w.saturating_sub(4);

    for row in 0..modal_h {
        queue!(
            stdout,
            MoveTo(x0 as u16, (y0 + row) as u16),
            SetBackgroundColor(theme.bg),
            SetForegroundColor(theme.fg),
            Print(" ".repeat(modal_w))
        )?;
    }

    let title = if find.replace_mode {
        " FIND & REPLACE "
    } else {
        " FIND "
    };
    let dashes = modal_w.saturating_sub(2 + title.len());
    let left = dashes / 2;
    let top = format!(
        "+{}{}{}+",
        "-".repeat(left),
        title,
        "-".repeat(dashes - left)
    );

    let status = if find.query.is_empty() {
        "Type to search".to_string()
    } else if total_matches == 0 {
        "No matches".to_string()
    } else {
        format!(
            "Match {} of {}",
            find.match_index.min(total_matches - 1) + 1,
            total_matches
        )
    };
    let case_label = if find.case_sensitive { " [Aa]" } else { "" };

    let mut rows = vec![
        format!(
            " Find: {}{}",
            find.query,
            if find.field == FindField::Query {
                "▌"
            } else {
                ""
            }
        ),
        format!(" {}{}", status, case_label),
    ];
    if find.replace_mode {
        rows.push(format!(
            " Replace: {}{}",
            find.replacement,
            if find.field == FindField::Replacement {
                "▌"
            } else {
                ""
            }
        ));
        rows.push(" Enter/↓ next · ↑ prev · Tab field · ^R one · ^⇧R all".to_string());
        rows.push(" F2 replace one · F3 replace all · Esc close".to_string());
    } else {
        rows.push(" Enter/↓ next · ↑ prev · Tab case · Esc close".to_string());
    }

    for (row, text) in rows.iter().enumerate() {
        let emphasized = row == 0 || (find.replace_mode && row == 2);
        queue!(
            stdout,
            MoveTo((x0 + 1) as u16, (y0 + 1 + row) as u16),
            SetForegroundColor(if emphasized { theme.keyword } else { theme.fg }),
            SetBackgroundColor(theme.bg),
            Print(truncate(text, inner))
        )?;
    }

    queue!(
        stdout,
        MoveTo(x0 as u16, y0 as u16),
        SetForegroundColor(theme.keyword),
        SetBackgroundColor(theme.bg),
        Print(top)
    )?;
    let bottom = format!("+{}+", "-".repeat(modal_w.saturating_sub(2)));
    queue!(
        stdout,
        MoveTo(x0 as u16, (y0 + modal_h - 1) as u16),
        SetForegroundColor(theme.keyword),
        SetBackgroundColor(theme.bg),
        Print(bottom)
    )?;
    queue!(stdout, ResetColor)?;
    Ok(())
}

fn wrap_lines(lines: &[String], width: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in lines {
        out.extend(wrap_text(line, width));
    }
    out
}

fn wrap_text(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![String::new()];
    }
    if text.is_empty() {
        return vec![String::new()];
    }

    let indent_count = text.chars().take_while(|c| c.is_whitespace()).count();
    let indent: String = text.chars().take(indent_count).collect();
    let inner = width.saturating_sub(indent_count).max(1);
    let body: String = text.chars().skip(indent_count).collect();
    if body.is_empty() {
        return vec![indent];
    }

    let mut result = Vec::new();
    let mut current = String::new();
    for word in body.split_whitespace() {
        let word_len = word.chars().count();
        if current.is_empty() {
            push_wrapped_word(word, inner, &indent, &mut current, &mut result);
        } else if current.chars().count() + 1 + word_len <= inner {
            current.push(' ');
            current.push_str(word);
        } else {
            result.push(format!("{indent}{current}"));
            current.clear();
            push_wrapped_word(word, inner, &indent, &mut current, &mut result);
        }
    }
    if !current.is_empty() {
        result.push(format!("{indent}{current}"));
    }
    if result.is_empty() {
        result.push(indent);
    }
    result
}

fn push_wrapped_word(
    word: &str,
    inner: usize,
    indent: &str,
    current: &mut String,
    result: &mut Vec<String>,
) {
    if word.chars().count() <= inner {
        current.push_str(word);
        return;
    }
    let mut remaining = word;
    while remaining.chars().count() > inner {
        let chunk: String = remaining.chars().take(inner).collect();
        result.push(format!("{indent}{chunk}"));
        remaining = &remaining[chunk.len()..];
    }
    current.push_str(remaining);
}

fn help_lines() -> Vec<String> {
    vec![
        format!("ZANNO {}", env!("CARGO_PKG_VERSION")),
        "A tiny terminal-first editor with mouse selection and VSCode-like colors.".to_string(),
        String::new(),
        "KEYBINDINGS".to_string(),
        "  Ctrl/Cmd+S        Save (asks for a name for a new file)".to_string(),
        "  Ctrl/Cmd+O        Open a file".to_string(),
        "  Ctrl/Cmd+N        New empty buffer".to_string(),
        "  Ctrl/Cmd+A        Select all".to_string(),
        "  Ctrl/Cmd+F        Find (live search in a modal)".to_string(),
        "  Ctrl/Cmd+H        Find and replace (in a modal)".to_string(),
        "  Ctrl/Cmd+C        Copy selection (or the current line)".to_string(),
        "  Ctrl/Cmd+V        Paste from the clipboard".to_string(),
        "  Ctrl/Cmd+X        Cut selection (or the current line)".to_string(),
        "  Ctrl/Cmd+Z        Undo (Ctrl/Cmd+Shift+Z to redo)".to_string(),
        "  Ctrl/Cmd+Q        Quit (asks to save when there are unsaved changes)".to_string(),
        "  Enter             New line with automatic indentation".to_string(),
        "  Long lines        Wrap on whole words with a right margin".to_string(),
        "  Tab               Insert spaces".to_string(),
        "  Backspace/Delete  Delete backwards / forwards".to_string(),
        "  Shift+arrows      Extend the selection".to_string(),
        "  Home/End          Start / end of the current line".to_string(),
        "  PageUp/PageDown   Move one screen up / down".to_string(),
        "  F2 / F3           Replace one / replace all (in find-replace modal)".to_string(),
        "  Esc               Clear the selection or cancel a prompt".to_string(),
        "  F1                Open / close this help".to_string(),
        String::new(),
        "MOUSE".to_string(),
        "  Left click        Place the cursor".to_string(),
        "  Left drag         Select text".to_string(),
        "  Wheel             Scroll the document, or this modal when open".to_string(),
        "  Use --no-mouse to disable mouse capture on terminals without drag events.".to_string(),
        String::new(),
        "CLIPBOARD AND COLORS".to_string(),
        "  Copy uses the native clipboard, then falls back to OSC 52 over SSH.".to_string(),
        "  The terminal's own Cmd/Ctrl+V works through bracketed paste.".to_string(),
        "  Syntax colors follow VS Code Dark+ / Light+ for common languages.".to_string(),
        "  ZANNO_COLOR=truecolor|256|16|none overrides color depth detection.".to_string(),
        "  NO_COLOR=1 disables all colors.".to_string(),
        String::new(),
        "FIND AND REPLACE".to_string(),
        "  Ctrl/Cmd+F opens Find, Ctrl/Cmd+H opens Find and Replace.".to_string(),
        "  A selection is used as the initial search term.".to_string(),
        "  Type to search live; Enter or Down jumps to the next match.".to_string(),
        "  Up jumps to the previous match; Tab switches fields, or toggles case.".to_string(),
        "  Ctrl/Cmd+R replaces the current match, Ctrl/Cmd+Shift+R replaces all.".to_string(),
        "  F2 / F3 are alternatives to replace one / replace all.".to_string(),
        "  Esc closes the modal. The mouse wheel moves between matches.".to_string(),
        String::new(),
        "LICENSE".to_string(),
        "MIT License".to_string(),
        "Copyright (c) 2026 zanno contributors".to_string(),
        "Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the \"Software\"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:".to_string(),
        "The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.".to_string(),
        "THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.".to_string(),
    ]
}

fn kinds_for_line(spans: &[(usize, Kind)], len: usize) -> Vec<Kind> {
    let mut kinds = vec![Kind::Plain; len];
    for (n, (start, kind)) in spans.iter().enumerate() {
        if *start >= len {
            continue;
        }
        let end = spans
            .get(n + 1)
            .map(|(idx, _)| *idx)
            .unwrap_or(len)
            .min(len);
        for slot in kinds[*start..end].iter_mut() {
            *slot = *kind;
        }
    }
    kinds
}

fn selection_range(selection: Option<(Pos, Pos)>, y: usize, len: usize) -> Option<(usize, usize)> {
    let (a, b) = selection?;
    if y < a.y || y > b.y {
        return None;
    }
    let start = if y == a.y { a.x.min(len) } else { 0 };
    let end = if y == b.y { b.x.min(len) } else { len };
    (start <= end).then_some((start, end))
}

fn write_segment(
    stdout: &mut impl Write,
    text: &str,
    kind: Kind,
    flag: u8,
    theme: Theme,
) -> io::Result<()> {
    let (fg, bg) = match flag {
        3 => (theme.selection_fg, theme.selection_bg),
        2 => (theme.current_match_fg, theme.current_match_bg),
        1 => (theme.match_fg, theme.match_bg),
        _ => (theme.color_for(kind), theme.bg),
    };
    queue!(
        stdout,
        SetForegroundColor(fg),
        SetBackgroundColor(bg),
        Print(text.to_string())
    )
}

fn collect_matches(lines: &[Vec<char>], query: &str, case_sensitive: bool) -> Vec<(Pos, Pos)> {
    let needle: Vec<char> = query.chars().collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (y, line) in lines.iter().enumerate() {
        if line.len() < needle.len() {
            continue;
        }
        for x in 0..=line.len() - needle.len() {
            let found = needle.iter().enumerate().all(|(offset, wanted)| {
                let got = line[x + offset];
                if case_sensitive {
                    got == *wanted
                } else if got.is_ascii() && wanted.is_ascii() {
                    got.eq_ignore_ascii_case(wanted)
                } else {
                    got.to_lowercase().eq(wanted.to_lowercase())
                }
            });
            if found {
                out.push((Pos::new(y, x), Pos::new(y, x + needle.len())));
            }
        }
    }
    out
}

fn display_width(text: &str, tab_width: usize) -> usize {
    let mut width = 0;
    for ch in text.chars() {
        if ch == '\t' {
            width += tab_width - (width % tab_width);
        } else {
            width += unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        }
    }
    width
}

fn char_width(ch: char, col: usize, tab_width: usize) -> usize {
    if ch == '\t' {
        tab_width - (col % tab_width)
    } else {
        unicode_width::UnicodeWidthChar::width(ch).unwrap_or(1)
    }
}

fn build_wrap(
    lines: &[Vec<char>],
    width: u16,
    tab_width: usize,
    gutter: usize,
    margin: usize,
) -> WrapModel {
    let text_cols = (width as usize).saturating_sub(gutter + margin).max(1);
    let mut rows = Vec::new();
    let mut line_rows = Vec::with_capacity(lines.len());
    for (y, chars) in lines.iter().enumerate() {
        let first = rows.len();
        let mut start = 0usize;
        let mut col = 0usize;
        let mut last_break: Option<usize> = None;
        for (i, &ch) in chars.iter().enumerate() {
            let width = char_width(ch, col, tab_width);
            if col + width > text_cols && i > start {
                // Break after the last whitespace so a word is never cut in
                // half. A single word longer than the row still has to split.
                let end = last_break.filter(|&at| at > start).unwrap_or(i);
                rows.push(VisualRow { y, start, end });
                start = end;
                col = 0;
                last_break = None;
                for j in start..=i {
                    col += char_width(chars[j], col, tab_width);
                    if chars[j].is_whitespace() {
                        last_break = Some(j + 1);
                    }
                }
            } else {
                col += width;
                if ch.is_whitespace() {
                    last_break = Some(i + 1);
                }
            }
        }
        rows.push(VisualRow {
            y,
            start,
            end: chars.len(),
        });
        line_rows.push((first, rows.len() - first));
    }
    WrapModel { rows, line_rows }
}

fn char_index_in_range(
    chars: &[char],
    start: usize,
    end: usize,
    target: usize,
    tab_width: usize,
) -> usize {
    let mut col = 0usize;
    for i in start..end {
        if col >= target {
            return i;
        }
        let width = char_width(chars[i], col, tab_width);
        if col + width > target {
            return i;
        }
        col += width;
    }
    end
}

fn truncate(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    if text.chars().count() > max && max > 0 {
        out.pop();
        out.push('…');
    }
    out
}
