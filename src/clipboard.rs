use arboard::Clipboard;
use std::io::Write;

pub enum CopyStatus {
    Native,
    Osc52,
}

/// Copies using the native clipboard when available, with an OSC 52 fallback
/// that also works inside SSH sessions and terminals such as iTerm2 / Windows Terminal.
pub fn copy(text: &str) -> CopyStatus {
    if let Ok(mut clipboard) = Clipboard::new() {
        if clipboard.set_text(text).is_ok() {
            return CopyStatus::Native;
        }
    }
    osc52(text);
    CopyStatus::Osc52
}

/// Reads the native clipboard. Terminal-native paste is handled separately by
/// crossterm's bracketed-paste events, so this is only needed for Ctrl/Cmd+V.
pub fn paste() -> Option<String> {
    let mut clipboard = Clipboard::new().ok()?;
    clipboard.get_text().ok()
}

fn osc52(text: &str) {
    let mut stdout = std::io::stdout();
    let _ = write!(stdout, "\x1b]52;c;{}\x07", base64(text.as_bytes()));
    let _ = stdout.flush();
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64[((n >> 18) & 63) as usize] as char);
        out.push(B64[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            B64[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_known_values() {
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"zanno"), "emFubm8=");
    }
}
