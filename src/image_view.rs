//! A tiny inline image viewer.
//!
//! Terminals cannot display pixels directly, so images are drawn with the
//! upper-half-block character: its foreground color is the top pixel and its
//! background color is the pixel below. This works in Terminal.app too, where
//! inline-image protocols (iTerm2, Kitty, Sixel) are not supported.

use crate::color::{self, Depth};
use crate::theme::Theme;
use crossterm::cursor::MoveTo;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::style::{Color, Print, ResetColor, SetBackgroundColor, SetForegroundColor};
use crossterm::terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{execute, queue};
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageReader};
use std::fs;
use std::io::{self, Read, Stdout, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const HALF_BLOCK: char = '▀';
const RAMP: &[u8] = b" .:-=+*#%@";

/// Decide whether a path should open in the image viewer instead of the editor.
pub fn is_image(path: &Path) -> bool {
    const EXTENSIONS: &[&str] = &[
        "jpg", "jpeg", "png", "gif", "webp", "bmp", "tif", "tiff", "ico", "tga", "qoi", "pnm",
        "ppm", "pgm", "hdr",
    ];
    if let Some(ext) = path.extension().and_then(|value| value.to_str()) {
        if EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()) {
            return true;
        }
    }

    // Also catch extensionless files by looking at their magic bytes.
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut head = [0u8; 16];
    let n = file.read(&mut head).unwrap_or(0);
    (n >= 3 && head[..3] == [0xff, 0xd8, 0xff])
        || (n >= 8 && head[..8] == [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'])
        || (n >= 4 && &head[..4] == b"GIF8")
        || (n >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP")
        || (n >= 2 && &head[..2] == b"BM")
}

pub fn run(path: PathBuf, mouse: bool, theme_name: &str) -> io::Result<()> {
    let mut viewer = ImageViewer::new(path, mouse, theme_name)?;
    viewer.run()
}

struct ImageViewer {
    path: PathBuf,
    image: DynamicImage,
    stdout: Stdout,
    width: u16,
    height: u16,
    theme: Theme,
    depth: Depth,
    mouse: bool,
    image_rows: Vec<Vec<u8>>,
    image_key: (u16, u16),
    frame_rows: Vec<Vec<u8>>,
    done: bool,
}

impl ImageViewer {
    fn new(path: PathBuf, mouse: bool, theme_name: &str) -> io::Result<Self> {
        let image = ImageReader::open(&path)
            .map_err(|err| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("cannot open {}: {err}", path.display()),
                )
            })?
            .with_guessed_format()
            .map_err(|err| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("cannot read {}: {err}", path.display()),
                )
            })?
            .decode()
            .map_err(|err| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("cannot decode {}: {err}", path.display()),
                )
            })?;
        let (width, height) = terminal::size().unwrap_or((80, 24));
        let depth = color::depth();
        Ok(Self {
            path,
            image,
            stdout: io::stdout(),
            width,
            height,
            theme: Theme::named(theme_name).adapted(depth),
            depth,
            mouse,
            image_rows: Vec::new(),
            image_key: (0, 0),
            frame_rows: Vec::new(),
            done: false,
        })
    }

    fn run(&mut self) -> io::Result<()> {
        self.setup()?;
        let result = self.event_loop();
        self.teardown();
        result
    }

    fn setup(&mut self) -> io::Result<()> {
        terminal::enable_raw_mode()?;
        execute!(self.stdout, EnterAlternateScreen)?;
        execute!(self.stdout, Print("\x1b[?7l"))?;
        if self.mouse {
            execute!(self.stdout, event::EnableMouseCapture)?;
        }
        execute!(
            self.stdout,
            MoveTo(0, 0),
            SetBackgroundColor(self.theme.bg),
            SetForegroundColor(self.theme.fg),
            Clear(ClearType::All)
        )?;
        Ok(())
    }

    fn teardown(&mut self) {
        if self.mouse {
            let _ = execute!(self.stdout, event::DisableMouseCapture);
        }
        let _ = execute!(
            self.stdout,
            Print("\x1b[?7h"),
            LeaveAlternateScreen,
            ResetColor
        );
        let _ = terminal::disable_raw_mode();
    }

    fn event_loop(&mut self) -> io::Result<()> {
        self.render()?;
        while !self.done {
            if event::poll(Duration::from_millis(200))? {
                while !self.done && event::poll(Duration::ZERO)? {
                    self.handle_event(event::read()?);
                }
                if !self.done {
                    self.render()?;
                }
            }
        }
        Ok(())
    }

    fn handle_event(&mut self, event: Event) {
        if let Event::Key(key) = event {
            if key.kind == KeyEventKind::Release {
                return;
            }
            let ctrl_c = key.modifiers.contains(KeyModifiers::CONTROL)
                && matches!(key.code, KeyCode::Char('c' | 'C'));
            if ctrl_c || matches!(key.code, KeyCode::Esc | KeyCode::Char('q' | 'Q')) {
                self.done = true;
            }
        }
    }

    /// Fit the image into the cell grid. Cells are about twice as tall as they
    /// are wide, so each cell shows one pixel column and two pixel rows.
    fn build_image_rows(&mut self, width: u16, height: u16) {
        if self.image_key == (width, height) {
            return;
        }
        self.image_key = (width, height);

        let cols = width as usize;
        let rows = height.saturating_sub(1) as usize; // last row is the status bar
        let mut result = vec![Vec::new(); rows];
        if cols == 0 || rows == 0 {
            self.image_rows = result;
            return;
        }

        let (source_w, source_h) = self.image.dimensions();
        let scale = (cols as f64 / source_w as f64).min(rows as f64 * 2.0 / source_h as f64);
        let cell_w = ((source_w as f64 * scale).round() as usize).clamp(1, cols);
        let cell_h = ((source_h as f64 * scale / 2.0).round() as usize).clamp(1, rows);
        let thumb = self
            .image
            .resize_exact(cell_w as u32, (cell_h * 2) as u32, FilterType::Triangle)
            .to_rgba8();
        let left = (cols - cell_w) / 2;
        let top = (rows - cell_h) / 2;

        for row in 0..rows {
            let mut out = Vec::new();
            let _ = queue!(out, MoveTo(0, row as u16));
            if row < top || row >= top + cell_h {
                result[row] = out;
                continue;
            }
            if left > 0 {
                let _ = queue!(out, Print(" ".repeat(left)));
            }
            let y = (row - top) * 2;

            if self.depth == Depth::None {
                let mut line = String::with_capacity(cell_w);
                for col in 0..cell_w {
                    let upper = thumb.get_pixel(col as u32, y as u32);
                    let lower = thumb.get_pixel(col as u32, (y + 1) as u32);
                    let sum = upper[0] as u32
                        + upper[1] as u32
                        + upper[2] as u32
                        + lower[0] as u32
                        + lower[1] as u32
                        + lower[2] as u32;
                    let lum = (sum / 6) as usize;
                    let index = lum * (RAMP.len() - 1) / 255;
                    line.push(RAMP[index.min(RAMP.len() - 1)] as char);
                }
                let _ = queue!(out, Print(line));
            } else {
                let mut last_fg: Option<Color> = None;
                let mut last_bg: Option<Color> = None;
                let mut run_fg: Option<Color> = None;
                let mut run_bg: Option<Color> = None;
                let mut run = String::new();
                for col in 0..cell_w {
                    let upper = thumb.get_pixel(col as u32, y as u32);
                    let lower = thumb.get_pixel(col as u32, (y + 1) as u32);
                    let fg = color::adapt(
                        Color::Rgb {
                            r: upper[0],
                            g: upper[1],
                            b: upper[2],
                        },
                        self.depth,
                    );
                    let bg = color::adapt(
                        Color::Rgb {
                            r: lower[0],
                            g: lower[1],
                            b: lower[2],
                        },
                        self.depth,
                    );
                    if Some(fg) != run_fg || Some(bg) != run_bg {
                        if !run.is_empty() {
                            let _ = queue!(out, Print(&run));
                            run.clear();
                        }
                        if Some(fg) != last_fg {
                            let _ = queue!(out, SetForegroundColor(fg));
                            last_fg = Some(fg);
                        }
                        if Some(bg) != last_bg {
                            let _ = queue!(out, SetBackgroundColor(bg));
                            last_bg = Some(bg);
                        }
                        run_fg = Some(fg);
                        run_bg = Some(bg);
                    }
                    run.push(HALF_BLOCK);
                }
                if !run.is_empty() {
                    let _ = queue!(out, Print(&run));
                }
            }
            let _ = queue!(out, ResetColor);
            result[row] = out;
        }
        self.image_rows = result;
    }

    fn status_row(&self, width: u16, height: u16) -> Vec<u8> {
        use unicode_width::UnicodeWidthStr;

        let name = self
            .path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("image");
        let (w, h) = self.image.dimensions();
        let left = format!(" ZANNO  {name}  {w}x{h} px  [image]");
        let right = " q / Esc  close ";
        let gap = (width as usize).saturating_sub(left.width() + right.width());
        let status = format!("{left}{}{right}", " ".repeat(gap));
        let status: String = status.chars().take(width as usize).collect();
        let mut out = Vec::new();
        let _ = queue!(
            out,
            MoveTo(0, height.saturating_sub(1)),
            SetBackgroundColor(self.theme.status_bg),
            SetForegroundColor(self.theme.status_fg),
            Print(status),
            ResetColor
        );
        out
    }

    fn render(&mut self) -> io::Result<()> {
        let (width, height) = terminal::size().unwrap_or((self.width, self.height));
        let resized = width != self.width || height != self.height;
        self.width = width;
        self.height = height;

        self.build_image_rows(width, height);
        let mut rows = self.image_rows.clone();
        rows.push(self.status_row(width, height));

        let mut frame = Vec::new();
        if resized || self.frame_rows.len() != rows.len() {
            for row in &rows {
                frame.extend_from_slice(row);
            }
        } else {
            for (old, new) in self.frame_rows.iter().zip(&rows) {
                if old != new {
                    frame.extend_from_slice(new);
                }
            }
        }
        let _ = queue!(frame, MoveTo(0, height.saturating_sub(1)), ResetColor);
        self.stdout.write_all(&frame)?;
        self.stdout.flush()?;
        self.frame_rows = rows;
        Ok(())
    }
}
