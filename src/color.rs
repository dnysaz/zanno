use crossterm::style::Color;
use std::env;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    True,
    Indexed256,
    Basic,
    None,
}

/// Detects how many colors the terminal can actually display.
///
/// Apple Terminal before macOS 26 accepts `38;2;R;G;B` but snaps it to its own
/// palette, which makes light text look dark. For those builds we quantize to
/// the xterm-256 palette ourselves.
pub fn depth() -> Depth {
    // NO_COLOR is a standard opt-out and wins over our own override.
    if env::var_os("NO_COLOR").is_some() {
        return Depth::None;
    }
    if let Ok(value) = env::var("ZANNO_COLOR") {
        match value.trim().to_ascii_lowercase().as_str() {
            "truecolor" | "24bit" => return Depth::True,
            "256" => return Depth::Indexed256,
            "16" => return Depth::Basic,
            "none" => return Depth::None,
            _ => {}
        }
    }

    let colorterm = env::var("COLORTERM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    if colorterm == "truecolor" || colorterm == "24bit" {
        return Depth::True;
    }

    let is_apple_terminal = env::var("TERM_PROGRAM")
        .map(|value| value == "Apple_Terminal")
        .unwrap_or(false);
    if is_apple_terminal {
        // Terminal build 464 (macOS 26 Tahoe) is the first with real 24-bit color.
        let build = env::var("TERM_PROGRAM_VERSION")
            .ok()
            .and_then(|value| value.split('.').next().and_then(|n| n.parse::<u32>().ok()))
            .unwrap_or(0);
        return if build >= 464 {
            Depth::True
        } else {
            Depth::Indexed256
        };
    }

    if env::var("TERM")
        .map(|term| term.contains("256color"))
        .unwrap_or(false)
    {
        Depth::Indexed256
    } else {
        Depth::Basic
    }
}

pub fn adapt(color: Color, depth: Depth) -> Color {
    match depth {
        Depth::True => color,
        Depth::None => Color::Reset,
        Depth::Indexed256 => match rgb(color) {
            Some(value) => Color::AnsiValue(nearest(&PALETTE_256, value) as u8),
            None => color,
        },
        Depth::Basic => match rgb(color) {
            Some(value) => Color::AnsiValue(nearest(&PALETTE_16, value) as u8),
            None => match color {
                Color::AnsiValue(value) => Color::AnsiValue(value % 16),
                other => other,
            },
        },
    }
}

fn rgb(color: Color) -> Option<(u16, u16, u16)> {
    match color {
        Color::Rgb { r, g, b } => Some((r as u16, g as u16, b as u16)),
        _ => None,
    }
}

fn nearest(palette: &[(u16, u16, u16)], target: (u16, u16, u16)) -> usize {
    let mut best = 0;
    let mut best_distance = u32::MAX;
    for (index, candidate) in palette.iter().enumerate() {
        let dr = candidate.0 as i32 - target.0 as i32;
        let dg = candidate.1 as i32 - target.1 as i32;
        let db = candidate.2 as i32 - target.2 as i32;
        let distance = (dr * dr + dg * dg + db * db) as u32;
        if distance < best_distance {
            best_distance = distance;
            best = index;
        }
    }
    best
}

const LEVELS: [u16; 6] = [0, 95, 135, 175, 215, 255];

fn build_palette_256() -> Vec<(u16, u16, u16)> {
    let mut palette = Vec::with_capacity(256);
    palette.extend_from_slice(&PALETTE_16);

    for r in LEVELS {
        for g in LEVELS {
            for b in LEVELS {
                palette.push((r, g, b));
            }
        }
    }
    for n in 0..24 {
        let value = 8 + n * 10;
        palette.push((value, value, value));
    }
    palette
}

static PALETTE_256: std::sync::LazyLock<Vec<(u16, u16, u16)>> =
    std::sync::LazyLock::new(build_palette_256);

const PALETTE_16: [(u16, u16, u16); 16] = [
    (0, 0, 0),
    (170, 0, 0),
    (0, 170, 0),
    (170, 170, 0),
    (0, 0, 170),
    (170, 0, 170),
    (0, 170, 170),
    (170, 170, 170),
    (85, 85, 85),
    (255, 85, 85),
    (85, 255, 85),
    (255, 255, 85),
    (85, 85, 255),
    (255, 85, 255),
    (85, 255, 255),
    (255, 255, 255),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_gray_maps_to_light_gray_index() {
        let adapted = adapt(
            Color::Rgb {
                r: 212,
                g: 212,
                b: 212,
            },
            Depth::Indexed256,
        );
        match adapted {
            Color::AnsiValue(index) => {
                let (r, g, b) = PALETTE_256[index as usize];
                assert!(r >= 200 && g >= 200 && b >= 200, "got {r},{g},{b}");
            }
            other => panic!("expected 256-color value, got {other:?}"),
        }
    }

    #[test]
    fn no_color_resets_everything() {
        assert_eq!(
            adapt(
                Color::Rgb {
                    r: 86,
                    g: 156,
                    b: 214,
                },
                Depth::None
            ),
            Color::Reset
        );
    }
}
