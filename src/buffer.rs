use std::fs;
use std::path::{Path, PathBuf};

/// A position in the buffer. `x` is a character index, not a byte index.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub y: usize,
    pub x: usize,
}

impl Pos {
    pub const fn new(y: usize, x: usize) -> Self {
        Self { y, x }
    }
}

/// Returns `(start, end)` in document order. `end` is exclusive.
pub fn ordered(a: Pos, b: Pos) -> (Pos, Pos) {
    if a <= b { (a, b) } else { (b, a) }
}

#[derive(Clone, Debug)]
pub struct Buffer {
    pub lines: Vec<Vec<char>>,
    pub path: Option<PathBuf>,
    pub modified: bool,
    pub language: String,
    /// Whether the saved file ends with a newline. Kept separate from `lines`
    /// because a trailing newline terminates the last line rather than adding
    /// an extra empty one.
    pub trailing_newline: bool,
    /// Whether the file originally used Windows CRLF line endings.
    pub crlf: bool,
    /// Bumped whenever text or language changes, so render caches know when
    /// to recompute whole-file state such as syntax-highlight entry states.
    pub revision: u64,
}

impl Default for Buffer {
    fn default() -> Self {
        Self::new()
    }
}

impl Buffer {
    pub fn new() -> Self {
        Self {
            lines: vec![Vec::new()],
            path: None,
            modified: false,
            language: "text".to_string(),
            trailing_newline: false,
            crlf: false,
            revision: 0,
        }
    }

    pub fn open(path: impl AsRef<Path>) -> std::io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        let text = fs::read_to_string(&path)?;
        let trailing_newline = text.ends_with('\n');
        let crlf = text.contains("\r\n");
        let mut lines: Vec<Vec<char>> = text
            .split('\n')
            .map(|l| {
                let l = l.strip_suffix('\r').unwrap_or(l);
                l.chars().collect()
            })
            .collect();
        // A trailing newline represents the end of the last line, not an extra empty line.
        if trailing_newline && lines.len() > 1 {
            lines.pop();
        }
        if lines.is_empty() {
            lines.push(Vec::new());
        }
        Ok(Self {
            lines,
            path: Some(path),
            modified: false,
            language: "text".to_string(),
            trailing_newline,
            crlf,
            revision: 0,
        })
    }

    /// Marks the buffer as changed for anything caching derived state.
    pub fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn set_lines(&mut self, lines: Vec<Vec<char>>) {
        self.lines = lines;
        self.touch();
    }

    pub fn set_language(&mut self, language: String) {
        self.language = language;
        self.touch();
    }

    pub fn display_name(&self) -> String {
        match &self.path {
            Some(p) => p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            None => "[no name]".to_string(),
        }
    }

    pub fn line_len(&self, y: usize) -> usize {
        self.lines.get(y).map_or(0, Vec::len)
    }

    pub fn clamp(&self, pos: Pos) -> Pos {
        let y = pos.y.min(self.lines.len().saturating_sub(1));
        Pos::new(y, pos.x.min(self.line_len(y)))
    }

    pub fn text_between(&self, a: Pos, b: Pos) -> String {
        let (a, b) = ordered(a, b);
        if a.y >= self.lines.len() || b.y >= self.lines.len() {
            return String::new();
        }
        if a.y == b.y {
            return self.lines[a.y][a.x.min(self.line_len(a.y))..b.x.min(self.line_len(b.y))]
                .iter()
                .collect();
        }

        let mut out = String::new();
        out.extend(self.lines[a.y][a.x.min(self.line_len(a.y))..].iter());
        out.push('\n');
        for y in a.y + 1..b.y {
            if y < self.lines.len() {
                out.extend(self.lines[y].iter());
                out.push('\n');
            }
        }
        if b.y < self.lines.len() {
            out.extend(self.lines[b.y][..b.x.min(self.line_len(b.y))].iter());
        }
        out
    }

    /// Inserts `s` at `at` and returns the position just after the inserted text.
    pub fn insert_str(&mut self, at: Pos, s: &str) -> Pos {
        let at = self.clamp(at);
        let parts: Vec<&str> = s.split('\n').collect();
        let before: Vec<char> = self.lines[at.y][..at.x].to_vec();
        let after: Vec<char> = self.lines[at.y][at.x..].to_vec();

        let mut rebuilt = Vec::with_capacity(self.lines.len() + parts.len());
        rebuilt.extend_from_slice(&self.lines[..at.y]);

        if parts.len() == 1 {
            let mut line = before;
            line.extend(parts[0].chars());
            line.extend(after);
            rebuilt.push(line);
        } else {
            let mut first = before;
            first.extend(parts[0].chars());
            rebuilt.push(first);

            for part in &parts[1..parts.len() - 1] {
                rebuilt.push(part.chars().collect());
            }

            let mut last: Vec<char> = parts[parts.len() - 1].chars().collect();
            last.extend(after);
            rebuilt.push(last);
        }

        rebuilt.extend_from_slice(&self.lines[at.y + 1..]);
        self.lines = rebuilt;
        self.modified = true;
        self.touch();

        if parts.len() == 1 {
            Pos::new(at.y, at.x + parts[0].chars().count())
        } else {
            Pos::new(
                at.y + parts.len() - 1,
                parts[parts.len() - 1].chars().count(),
            )
        }
    }

    /// Deletes the exclusive range `(a, b]`... in practice callers pass ordered `(start, end)`.
    /// Returns the new cursor position.
    pub fn delete_range(&mut self, a: Pos, b: Pos) -> Pos {
        let (a, b) = ordered(a, b);
        if a.y >= self.lines.len() || b.y >= self.lines.len() {
            return self.clamp(a);
        }

        if a.y == b.y {
            let line = &mut self.lines[a.y];
            let from = a.x.min(line.len());
            let to = b.x.min(line.len()).max(from);
            line.drain(from..to);
            self.modified = true;
            self.touch();
            return Pos::new(a.y, from);
        }

        let mut joined: Vec<char> = self.lines[a.y][..a.x.min(self.line_len(a.y))].to_vec();
        joined.extend_from_slice(&self.lines[b.y][b.x.min(self.line_len(b.y))..]);
        self.lines[a.y] = joined;
        self.lines.drain(a.y + 1..=b.y);
        if self.lines.is_empty() {
            self.lines.push(Vec::new());
        }
        self.modified = true;
        self.touch();
        Pos::new(a.y, a.x)
    }

    pub fn leading_whitespace(&self, y: usize) -> String {
        self.lines
            .get(y)
            .map(|line| {
                line.iter()
                    .take_while(|c| **c == ' ' || **c == '\t')
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Joins the lines with the file's original line ending and restores its
    /// trailing newline, so opening and saving an untouched file is a no-op.
    pub fn serialize(&self) -> String {
        let newline = if self.crlf { "\r\n" } else { "\n" };
        let mut text = self
            .lines
            .iter()
            .map(|line| line.iter().collect::<String>())
            .collect::<Vec<_>>()
            .join(newline);
        if self.trailing_newline {
            text.push_str(newline);
        }
        text
    }

    pub fn save(&mut self) -> std::io::Result<()> {
        let Some(path) = self.path.clone() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "no file name",
            ));
        };
        fs::write(&path, self.serialize())?;
        self.path = Some(path);
        self.modified = false;
        Ok(())
    }

    pub fn save_as(&mut self, path: impl AsRef<Path>) -> std::io::Result<()> {
        let path = path.as_ref().to_path_buf();
        fs::write(&path, self.serialize())?;
        self.path = Some(path);
        self.modified = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_multiline() {
        let mut b = Buffer::new();
        let end = b.insert_str(Pos::new(0, 0), "a\nbc\nd");
        assert_eq!(b.lines.len(), 3);
        assert_eq!(b.lines[0], vec!['a']);
        assert_eq!(b.lines[1], vec!['b', 'c']);
        assert_eq!(b.lines[2], vec!['d']);
        assert_eq!(end, Pos::new(2, 1));
    }

    #[test]
    fn delete_multiline_joins_lines() {
        let mut b = Buffer::new();
        b.insert_str(Pos::new(0, 0), "hello\nworld");
        let pos = b.delete_range(Pos::new(0, 2), Pos::new(1, 2));
        assert_eq!(b.lines.len(), 1);
        assert_eq!(b.lines[0], vec!['h', 'e', 'r', 'l', 'd']);
        assert_eq!(pos, Pos::new(0, 2));
    }

    #[test]
    fn text_between_is_exclusive() {
        let mut b = Buffer::new();
        b.insert_str(Pos::new(0, 0), "abcdef");
        assert_eq!(b.text_between(Pos::new(0, 1), Pos::new(0, 4)), "bcd");
    }

    fn roundtrip(original: &str) -> String {
        let path = std::env::temp_dir().join(format!(
            "zanno-roundtrip-{}-{}.txt",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::write(&path, original).unwrap();
        let mut b = Buffer::open(&path).unwrap();
        b.save().unwrap();
        let result = fs::read_to_string(&path).unwrap();
        fs::remove_file(&path).unwrap();
        result
    }

    #[test]
    fn save_preserves_trailing_newline() {
        assert_eq!(roundtrip("alpha\nbeta\n"), "alpha\nbeta\n");
        assert_eq!(roundtrip("alpha\nbeta"), "alpha\nbeta");
        assert_eq!(roundtrip("\n"), "\n");
        assert_eq!(roundtrip(""), "");
    }

    #[test]
    fn save_preserves_crlf() {
        assert_eq!(roundtrip("alpha\r\nbeta\r\n"), "alpha\r\nbeta\r\n");
        let mut b = Buffer::new();
        b.insert_str(Pos::new(0, 0), "a\nb");
        b.crlf = true;
        b.trailing_newline = true;
        assert_eq!(b.serialize(), "a\r\nb\r\n");
    }
}
