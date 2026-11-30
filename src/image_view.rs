//! A tiny inline image viewer.
//!
//! Terminals that support a native graphics protocol (iTerm2, Kitty or Sixel)
//! get the original image, at full quality. Terminals that do not — including
//! Terminal.app — fall back to colored upper-half-block characters, where the
//! foreground is the top pixel and the background is the pixel below.

use crate::color::{self, Depth};
use crate::theme::Theme;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use crossterm::cursor::{Hide, MoveTo, Show};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::style::{Color, Print, ResetColor, SetBackgroundColor, SetForegroundColor};
use crossterm::terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{execute, queue};
use icy_sixel::{PixelAspectRatio, SixelImage};
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageFormat, ImageReader, RgbaImage};
use std::env;
use std::fs;
use std::io::{self, Cursor, Read, Stdout, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const HALF_BLOCK: char = '▀';
const RAMP: &[u8] = b" .:-=+*#%@";
/// 4x4 ordered dithering softens banding when only 256 (or 16) colors exist.
const BAYER_4X4: [i16; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
/// Approximate cell size, used only to center and crop native images. The
/// graphics protocols themselves keep the original pixels, so no detail is lost.
const CELL_PIXELS_W: usize = 8;
const CELL_PIXELS_H: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    /// One source pixel column and two source pixel rows per cell: no resizing.
    Actual,
    /// Downscale the whole image to fit the terminal (loses fine detail).
    Fit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ImageProtocol {
    ITerm2,
    Kitty,
    Sixel,
    /// Text-only half-blocks, for Terminal.app and similar terminals.
    HalfBlock,
}

fn detect_protocol() -> ImageProtocol {
    if let Ok(value) = env::var("ZANNO_IMAGE_PROTOCOL") {
        match value.trim().to_ascii_lowercase().as_str() {
            "iterm2" | "iterm" => return ImageProtocol::ITerm2,
            "kitty" => return ImageProtocol::Kitty,
            "sixel" => return ImageProtocol::Sixel,
            "block" | "halfblock" | "half-block" | "none" => return ImageProtocol::HalfBlock,
            _ => {}
        }
    }

    let program = env::var("TERM_PROGRAM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    if program == "iterm.app" || program == "wezterm" {
        return ImageProtocol::ITerm2;
    }
    if env::var_os("KITTY_WINDOW_ID").is_some() || matches!(program.as_str(), "kitty" | "ghostty") {
        return ImageProtocol::Kitty;
    }
    let term = env::var("TERM").unwrap_or_default().to_ascii_lowercase();
    if matches!(program.as_str(), "mintty" | "contour" | "foot")
        || env::var_os("WT_SESSION").is_some()
        || term.contains("sixel")
    {
        return ImageProtocol::Sixel;
    }
    ImageProtocol::HalfBlock
}

fn encode_png(image: &DynamicImage) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    Ok(bytes)
}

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
    image: DynamicImage,
    pixels: RgbaImage,
    /// Lossless PNG of the decoded image, used by iTerm2/Kitty protocols.
    png_bytes: Vec<u8>,
    protocol: ImageProtocol,
    protocol_key: (u16, u16, ViewMode, usize, usize),
    stdout: Stdout,
    width: u16,
    height: u16,
    theme: Theme,
    depth: Depth,
    mouse: bool,
    mode: ViewMode,
    /// Top-left source pixel shown in `ViewMode::Actual`.
    offset: (usize, usize),
    image_rows: Vec<Vec<u8>>,
    image_key: (u16, u16, ViewMode, usize, usize),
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
        let pixels = image.to_rgba8();
        let png_bytes = encode_png(&image)?;
        let protocol = detect_protocol();
        Ok(Self {
            image,
            pixels,
            png_bytes,
            protocol,
            protocol_key: (0, 0, ViewMode::Fit, 0, 0),
            stdout: io::stdout(),
            width,
            height,
            theme: Theme::named(theme_name).adapted(depth),
            depth,
            mouse,
            mode: ViewMode::Fit,
            offset: (0, 0),
            image_rows: Vec::new(),
            image_key: (0, 0, ViewMode::Fit, 0, 0),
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
        execute!(self.stdout, EnterAlternateScreen, Hide)?;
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
        if self.protocol == ImageProtocol::Kitty {
            // Delete every placement so images do not leak into the shell.
            let _ = self.stdout.write_all(b"\x1b_Ga=D,d=A,q=2\x1b\\");
            let _ = self.stdout.flush();
        }
        let _ = execute!(
            self.stdout,
            Print("\x1b[?7h"),
            LeaveAlternateScreen,
            Show,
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
        match event {
            Event::Key(key) => {
                if key.kind == KeyEventKind::Release {
                    return;
                }
                let ctrl_c = key.modifiers.contains(KeyModifiers::CONTROL)
                    && matches!(key.code, KeyCode::Char('c' | 'C'));
                if ctrl_c || matches!(key.code, KeyCode::Esc | KeyCode::Char('q' | 'Q')) {
                    self.done = true;
                    return;
                }
                let step = if key.modifiers.contains(KeyModifiers::SHIFT) {
                    10
                } else {
                    1
                };
                match key.code {
                    KeyCode::Char('f' | 'F') => {
                        self.mode = ViewMode::Fit;
                        self.offset = (0, 0);
                    }
                    KeyCode::Char('1') => {
                        self.mode = ViewMode::Actual;
                        self.offset = (0, 0);
                    }
                    KeyCode::Left | KeyCode::Char('h') => {
                        self.offset.0 = self.offset.0.saturating_sub(step);
                    }
                    KeyCode::Right | KeyCode::Char('l') => {
                        self.offset.0 = self.offset.0.saturating_add(step);
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        self.offset.1 = self.offset.1.saturating_sub(step * 2);
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        self.offset.1 = self.offset.1.saturating_add(step * 2);
                    }
                    KeyCode::PageUp => {
                        self.offset.1 = self.offset.1.saturating_sub(self.height as usize * 2);
                    }
                    KeyCode::PageDown => {
                        self.offset.1 = self.offset.1.saturating_add(self.height as usize * 2);
                    }
                    KeyCode::Home => self.offset = (0, 0),
                    _ => {}
                }
            }
            Event::Mouse(mouse) => {
                use crossterm::event::MouseEventKind;
                match mouse.kind {
                    MouseEventKind::ScrollUp => {
                        self.offset.1 = self.offset.1.saturating_sub(2);
                    }
                    MouseEventKind::ScrollDown => {
                        self.offset.1 = self.offset.1.saturating_add(2);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// Draw two source pixel rows into one terminal cell. `Actual` samples the
    /// original pixels directly (no resizing, so no detail is lost); `Fit`
    /// downsamples the whole image when the user wants to see all of it.
    fn build_image_rows(&mut self, width: u16, height: u16) {
        let cols = width as usize;
        let rows = height as usize;
        if cols == 0 || rows == 0 {
            self.image_key = (width, height, self.mode, 0, 0);
            self.image_rows = vec![Vec::new(); rows];
            return;
        }

        let (source_w, source_h) = self.image.dimensions();
        let (x0, y0) = self.clamp_offset(source_w as usize, source_h as usize, cols, rows);
        self.offset = (x0, y0);
        let key = (width, height, self.mode, x0, y0);
        if self.image_key == key {
            return;
        }
        self.image_key = key;

        let mut result = vec![Vec::new(); rows];
        match self.mode {
            ViewMode::Actual => {
                let visible_w = (source_w as usize).min(cols);
                let visible_rows = ((source_h as usize + 1) / 2).min(rows);
                let left = if visible_w < cols {
                    (cols - visible_w) / 2
                } else {
                    0
                };
                let top = if visible_rows < rows {
                    (rows - visible_rows) / 2
                } else {
                    0
                };
                for row in 0..rows {
                    let mut out = Vec::new();
                    let _ = queue!(out, MoveTo(0, row as u16));
                    if row >= top && row < top + visible_rows {
                        if left > 0 {
                            let _ = queue!(out, Print(" ".repeat(left)));
                        }
                        let y = y0 + (row - top) * 2;
                        self.append_pixel_row(
                            &mut out,
                            &self.pixels,
                            x0 as u32,
                            y as u32,
                            visible_w,
                        );
                    }
                    let _ = queue!(out, ResetColor);
                    result[row] = out;
                }
            }
            ViewMode::Fit => {
                // Never upscale: a cell already carries two pixel rows. Only
                // downscale, with a sharp filter, when the image is too large.
                let scale = (cols as f64 / source_w as f64)
                    .min(rows as f64 * 2.0 / source_h as f64)
                    .min(1.0);
                let cell_w = ((source_w as f64 * scale).round() as usize).clamp(1, cols);
                let cell_h = ((source_h as f64 * scale / 2.0).round() as usize).clamp(1, rows);
                let thumb = self
                    .image
                    .resize_exact(cell_w as u32, (cell_h * 2) as u32, FilterType::Lanczos3)
                    .to_rgba8();
                let left = (cols - cell_w) / 2;
                let top = (rows - cell_h) / 2;
                for row in 0..rows {
                    let mut out = Vec::new();
                    let _ = queue!(out, MoveTo(0, row as u16));
                    if row >= top && row < top + cell_h {
                        if left > 0 {
                            let _ = queue!(out, Print(" ".repeat(left)));
                        }
                        let y = (row - top) * 2;
                        self.append_pixel_row(&mut out, &thumb, 0, y as u32, cell_w);
                    }
                    let _ = queue!(out, ResetColor);
                    result[row] = out;
                }
            }
        }
        self.image_rows = result;
    }

    fn clamp_offset(
        &self,
        source_w: usize,
        source_h: usize,
        cols: usize,
        rows: usize,
    ) -> (usize, usize) {
        if self.mode == ViewMode::Fit {
            return (0, 0);
        }
        (
            self.offset.0.min(source_w.saturating_sub(cols)),
            self.offset.1.min(source_h.saturating_sub(rows * 2)),
        )
    }

    fn append_pixel_row(
        &self,
        out: &mut Vec<u8>,
        pixels: &RgbaImage,
        x0: u32,
        y: u32,
        count: usize,
    ) {
        if self.depth == Depth::None {
            let mut line = String::with_capacity(count);
            for col in 0..count {
                let upper = self.pixel_lum(pixels, x0 + col as u32, y);
                let lower = self.pixel_lum(pixels, x0 + col as u32, y + 1);
                let index = ((upper + lower) / 2) * (RAMP.len() - 1) / 255;
                line.push(RAMP[index.min(RAMP.len() - 1)] as char);
            }
            let _ = queue!(out, Print(line));
            return;
        }

        let mut last_fg: Option<Color> = None;
        let mut last_bg: Option<Color> = None;
        let mut run_fg: Option<Color> = None;
        let mut run_bg: Option<Color> = None;
        let mut run = String::new();
        for col in 0..count {
            let x = x0 + col as u32;
            let fg = self.pixel_color(pixels, x, y);
            let bg = self.pixel_color(pixels, x, y + 1);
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

    fn pixel_color(&self, pixels: &RgbaImage, x: u32, y: u32) -> Color {
        if x >= pixels.width() || y >= pixels.height() {
            return self.theme.bg;
        }
        let pixel = pixels.get_pixel(x, y);
        let mut rgb = Color::Rgb {
            r: pixel[0],
            g: pixel[1],
            b: pixel[2],
        };
        if matches!(self.depth, Depth::Indexed256 | Depth::Basic) {
            let bias = BAYER_4X4[(y as usize % 4) * 4 + x as usize % 4] - 8;
            rgb = Color::Rgb {
                r: (pixel[0] as i16 + bias * 2).clamp(0, 255) as u8,
                g: (pixel[1] as i16 + bias * 2).clamp(0, 255) as u8,
                b: (pixel[2] as i16 + bias * 2).clamp(0, 255) as u8,
            };
        }
        color::adapt(rgb, self.depth)
    }

    fn pixel_lum(&self, pixels: &RgbaImage, x: u32, y: u32) -> usize {
        if x >= pixels.width() || y >= pixels.height() {
            return 0;
        }
        let pixel = pixels.get_pixel(x, y);
        (pixel[0] as usize + pixel[1] as usize + pixel[2] as usize) / 3
    }

    fn render(&mut self) -> io::Result<()> {
        let (width, height) = terminal::size().unwrap_or((self.width, self.height));
        self.width = width;
        self.height = height;
        match self.protocol {
            ImageProtocol::HalfBlock => self.render_half_block(width, height),
            _ => self.emit_protocol(width, height),
        }
    }

    fn clear_for_protocol(&mut self) -> io::Result<()> {
        execute!(
            self.stdout,
            MoveTo(0, 0),
            SetBackgroundColor(self.theme.bg),
            SetForegroundColor(self.theme.fg),
            Clear(ClearType::All)
        )
    }

    fn emit_protocol(&mut self, width: u16, height: u16) -> io::Result<()> {
        let offset = self.protocol_offset(width, height);
        let key = (width, height, self.mode, offset.0, offset.1);
        if key == self.protocol_key {
            return Ok(());
        }
        self.protocol_key = key;
        match self.protocol {
            ImageProtocol::ITerm2 => self.emit_iterm2(width, height),
            ImageProtocol::Kitty => self.emit_kitty(width, height),
            ImageProtocol::Sixel => self.emit_sixel(width, height),
            ImageProtocol::HalfBlock => self.render_half_block(width, height),
        }
    }

    /// Keep panning inside the image. Native protocols use an estimated cell
    /// size because no terminal exposes its exact pixel dimensions portably.
    fn protocol_offset(&mut self, width: u16, height: u16) -> (usize, usize) {
        if self.mode == ViewMode::Fit {
            self.offset = (0, 0);
            return self.offset;
        }
        let (source_w, source_h) = self.image.dimensions();
        let max_x = (source_w as usize).saturating_sub(width as usize * CELL_PIXELS_W);
        let max_y = (source_h as usize).saturating_sub(height as usize * CELL_PIXELS_H);
        self.offset = (self.offset.0.min(max_x), self.offset.1.min(max_y));
        self.offset
    }

    /// PNG bytes, pixel size and cell position for iTerm2 and Kitty. Fit sends
    /// the whole decoded image; 1:1 crops the viewport so arrows and the wheel
    /// can pan without resampling any pixels.
    fn protocol_view(
        &mut self,
        width: u16,
        height: u16,
    ) -> io::Result<(Vec<u8>, usize, usize, u16, u16)> {
        let (source_w, source_h) = self.image.dimensions();
        let (source_w, source_h) = (source_w as usize, source_h as usize);
        let (x0, y0) = self.protocol_offset(width, height);
        if self.mode == ViewMode::Fit {
            return Ok((self.png_bytes.clone(), source_w, source_h, 0, 0));
        }
        let view_w = source_w.min(width as usize * CELL_PIXELS_W).max(1);
        let view_h = source_h.min(height as usize * CELL_PIXELS_H).max(1);
        let crop = self
            .image
            .crop_imm(x0 as u32, y0 as u32, view_w as u32, view_h as u32);
        let bytes = encode_png(&crop)?;
        let left = ((width as usize).saturating_sub(view_w.div_ceil(CELL_PIXELS_W)) / 2) as u16;
        let top = ((height as usize).saturating_sub(view_h.div_ceil(CELL_PIXELS_H)) / 2) as u16;
        Ok((bytes, view_w, view_h, left, top))
    }

    /// Bitmap for Sixel, which cannot take a PNG directly.
    fn protocol_bitmap(
        &mut self,
        width: u16,
        height: u16,
    ) -> (DynamicImage, usize, usize, u16, u16) {
        let (source_w, source_h) = self.image.dimensions();
        let (source_w, source_h) = (source_w as usize, source_h as usize);
        let (x0, y0) = self.protocol_offset(width, height);
        let (bitmap, view_w, view_h) = if self.mode == ViewMode::Fit {
            let max_w = width as usize * CELL_PIXELS_W;
            let max_h = height as usize * CELL_PIXELS_H;
            let scale = (max_w as f64 / source_w as f64)
                .min(max_h as f64 / source_h as f64)
                .min(1.0);
            let target_w = ((source_w as f64 * scale).round() as usize).max(1);
            let target_h = ((source_h as f64 * scale).round() as usize).max(1);
            (
                self.image
                    .resize_exact(target_w as u32, target_h as u32, FilterType::Lanczos3),
                target_w,
                target_h,
            )
        } else {
            let view_w = source_w.min(width as usize * CELL_PIXELS_W).max(1);
            let view_h = source_h.min(height as usize * CELL_PIXELS_H).max(1);
            (
                self.image
                    .crop_imm(x0 as u32, y0 as u32, view_w as u32, view_h as u32),
                view_w,
                view_h,
            )
        };
        let left = ((width as usize).saturating_sub(view_w.div_ceil(CELL_PIXELS_W)) / 2) as u16;
        let top = ((height as usize).saturating_sub(view_h.div_ceil(CELL_PIXELS_H)) / 2) as u16;
        (bitmap, view_w, view_h, left, top)
    }

    /// iTerm2 and WezTerm accept PNG data directly, so the decoded image is
    /// transmitted losslessly and scaled by the terminal itself.
    fn emit_iterm2(&mut self, width: u16, height: u16) -> io::Result<()> {
        let (png, _, _, left, top) = self.protocol_view(width, height)?;
        self.clear_for_protocol()?;
        execute!(self.stdout, MoveTo(left, top))?;
        let size = if self.mode == ViewMode::Fit {
            format!("width={width}c;height={height}c")
        } else {
            "width=auto;height=auto".to_string()
        };
        let encoded = BASE64.encode(&png);
        let sequence =
            format!("\x1b]1337;File=inline=1;preserveAspectRatio=1;{size}:{encoded}\x07");
        self.stdout.write_all(sequence.as_bytes())?;
        self.stdout.flush()
    }

    /// Kitty, Ghostty and compatible terminals use APC `G` sequences. Payload
    /// chunks must be at most 4096 base64 bytes.
    fn emit_kitty(&mut self, width: u16, height: u16) -> io::Result<()> {
        let (png, _, _, left, top) = self.protocol_view(width, height)?;
        self.clear_for_protocol()?;
        execute!(self.stdout, MoveTo(left, top))?;
        let encoded = BASE64.encode(&png);
        let chunks: Vec<&[u8]> = encoded.as_bytes().chunks(4096).collect();
        let last = chunks.len().saturating_sub(1);
        for (index, chunk) in chunks.into_iter().enumerate() {
            let mut fields: Vec<String> = Vec::new();
            if index == 0 {
                fields.push("a=T".to_string());
                fields.push("f=100".to_string());
                if self.mode == ViewMode::Fit {
                    fields.push(format!("c={width}"));
                    fields.push(format!("r={height}"));
                }
                fields.push("C=1".to_string());
            }
            fields.push(format!("m={}", usize::from(index != last)));
            fields.push("q=2".to_string());
            let control = fields.join(",");
            self.stdout.write_all(b"\x1b_G")?;
            self.stdout.write_all(control.as_bytes())?;
            self.stdout.write_all(b";")?;
            self.stdout.write_all(chunk)?;
            self.stdout.write_all(b"\x1b\\")?;
        }
        self.stdout.flush()
    }

    /// Sixel terminals receive a quantized bitmap. Cell size is estimated at
    /// 8x16 pixels; `ZANNO_IMAGE_PROTOCOL=block` can be used if that looks off.
    fn emit_sixel(&mut self, width: u16, height: u16) -> io::Result<()> {
        let (bitmap, target_w, target_h, left, top) = self.protocol_bitmap(width, height);
        let sixel = match SixelImage::from_rgba(bitmap.into_rgba8().into_raw(), target_w, target_h)
            .with_aspect_ratio(PixelAspectRatio::Square)
            .encode()
        {
            Ok(value) => value,
            Err(_) => {
                self.protocol = ImageProtocol::HalfBlock;
                return self.render_half_block(width, height);
            }
        };
        self.clear_for_protocol()?;
        execute!(self.stdout, MoveTo(left, top))?;
        self.stdout.write_all(sixel.as_bytes())?;
        self.stdout.flush()
    }

    fn render_half_block(&mut self, width: u16, height: u16) -> io::Result<()> {
        let resized = width != self.width || height != self.height;
        self.build_image_rows(width, height);
        let rows = self.image_rows.clone();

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
        let _ = queue!(frame, ResetColor);
        self.stdout.write_all(&frame)?;
        self.stdout.flush()?;
        self.frame_rows = rows;
        Ok(())
    }
}
