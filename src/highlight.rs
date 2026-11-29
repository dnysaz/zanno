use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Plain,
    Keyword,
    String,
    Comment,
    Number,
    Type,
    Function,
    Preprocessor,
    Operator,
    Constant,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub block_comment: bool,
}

pub fn language_for_path(path: Option<&Path>) -> String {
    let Some(path) = path else {
        return "text".to_string();
    };
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let lang = match ext.as_str() {
        "rs" => "rust",
        "py" | "pyw" => "python",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "ts" | "tsx" => "typescript",
        "go" => "go",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" => "cpp",
        "java" => "java",
        "json" => "json",
        "md" | "markdown" => "markdown",
        "sh" | "bash" | "zsh" | "fish" => "shell",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "html" | "htm" | "xml" => "html",
        "css" | "scss" => "css",
        "sql" => "sql",
        "rb" => "ruby",
        "swift" => "swift",
        "kt" | "kts" => "kotlin",
        "php" => "php",
        _ => "text",
    };
    lang.to_string()
}

fn keywords(lang: &str) -> &'static [&'static str] {
    match lang {
        "rust" => &[
            "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
            "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod",
            "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super",
            "trait", "true", "type", "unsafe", "use", "where", "while", "try", "yield",
        ],
        "python" => &[
            "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
            "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in",
            "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while",
            "with", "yield", "match", "case",
        ],
        "javascript" | "typescript" => &[
            "as",
            "async",
            "await",
            "break",
            "case",
            "catch",
            "class",
            "const",
            "continue",
            "debugger",
            "default",
            "delete",
            "do",
            "else",
            "export",
            "extends",
            "finally",
            "for",
            "from",
            "function",
            "if",
            "import",
            "in",
            "instanceof",
            "interface",
            "let",
            "new",
            "of",
            "return",
            "static",
            "switch",
            "this",
            "throw",
            "try",
            "typeof",
            "var",
            "void",
            "while",
            "with",
            "yield",
            "implements",
            "readonly",
            "type",
        ],
        "go" => &[
            "break",
            "case",
            "chan",
            "const",
            "continue",
            "default",
            "defer",
            "else",
            "fallthrough",
            "for",
            "func",
            "go",
            "goto",
            "if",
            "import",
            "interface",
            "map",
            "package",
            "range",
            "return",
            "select",
            "struct",
            "switch",
            "type",
            "var",
        ],
        "c" | "cpp" | "java" | "swift" | "kotlin" | "php" => &[
            "auto",
            "break",
            "case",
            "catch",
            "class",
            "const",
            "continue",
            "default",
            "delete",
            "do",
            "else",
            "enum",
            "export",
            "extends",
            "final",
            "finally",
            "for",
            "foreach",
            "friend",
            "func",
            "goto",
            "if",
            "implements",
            "import",
            "inline",
            "instanceof",
            "interface",
            "mut",
            "namespace",
            "new",
            "override",
            "package",
            "private",
            "protected",
            "public",
            "register",
            "return",
            "static",
            "struct",
            "switch",
            "template",
            "this",
            "throw",
            "try",
            "typedef",
            "union",
            "using",
            "virtual",
            "void",
            "volatile",
            "while",
        ],
        "ruby" => &[
            "alias",
            "and",
            "begin",
            "break",
            "case",
            "class",
            "def",
            "do",
            "else",
            "elsif",
            "end",
            "ensure",
            "false",
            "for",
            "if",
            "in",
            "module",
            "next",
            "nil",
            "not",
            "or",
            "redo",
            "rescue",
            "retry",
            "return",
            "self",
            "super",
            "then",
            "true",
            "undef",
            "unless",
            "until",
            "when",
            "while",
            "yield",
            "require",
            "require_relative",
        ],
        "sql" => &[
            "select", "from", "where", "insert", "into", "values", "update", "set", "delete",
            "create", "table", "drop", "alter", "join", "on", "group", "by", "order", "having",
            "limit", "as", "and", "or", "not", "null", "true", "false", "distinct", "union",
        ],
        "shell" => &[
            "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case",
            "esac", "function", "in", "return", "export", "local", "source", "alias", "set",
        ],
        "json" => &["true", "false", "null"],
        _ => &[],
    }
}

fn types(lang: &str) -> &'static [&'static str] {
    match lang {
        "rust" => &[
            "bool", "char", "str", "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32",
            "u64", "u128", "usize", "f32", "f64", "String", "Vec", "Option", "Result", "Box",
            "Self",
        ],
        "python" => &[
            "int", "float", "str", "bool", "list", "dict", "set", "tuple", "None", "bytes",
        ],
        "javascript" | "typescript" => &[
            "string", "number", "boolean", "any", "unknown", "never", "void", "object", "Array",
            "Promise", "Map", "Set",
        ],
        "go" => &[
            "bool",
            "byte",
            "complex64",
            "complex128",
            "error",
            "float32",
            "float64",
            "int",
            "int8",
            "int16",
            "int32",
            "int64",
            "rune",
            "string",
            "uint",
            "uint8",
            "uint16",
            "uint32",
            "uint64",
        ],
        "c" | "cpp" => &[
            "char", "short", "int", "long", "float", "double", "void", "bool", "size_t", "auto",
            "std", "unsigned", "signed",
        ],
        "java" => &[
            "int", "long", "short", "byte", "float", "double", "boolean", "char", "void", "String",
            "Object",
        ],
        "ruby" => &[
            "Array", "Float", "Hash", "Integer", "NilClass", "String", "Symbol",
        ],
        _ => &[],
    }
}

fn push_span(out: &mut Vec<(usize, Kind)>, idx: usize, kind: Kind) {
    if let Some(last) = out.last_mut() {
        if last.0 == idx {
            last.1 = kind;
            return;
        }
        if last.1 == kind {
            return;
        }
    }
    out.push((idx, kind));
}

fn find_seq(chars: &[char], from: usize, seq: &[char]) -> Option<usize> {
    if seq.is_empty() || from + seq.len() > chars.len() {
        return None;
    }
    (from..=chars.len() - seq.len()).find(|&i| chars[i..i + seq.len()] == *seq)
}

fn classify(word: &str, line: &[char], after: usize, lang: &str) -> Kind {
    match word {
        "true" | "false" | "null" | "nil" | "None" | "NaN" | "Infinity" => {
            return Kind::Constant;
        }
        _ => {}
    }
    if keywords(lang).contains(&word) {
        return Kind::Keyword;
    }
    if types(lang).contains(&word) {
        return Kind::Type;
    }
    let mut i = after;
    while i < line.len() && line[i].is_whitespace() {
        i += 1;
    }
    if i < line.len() && line[i] == '(' {
        return Kind::Function;
    }
    Kind::Plain
}

fn is_operator(c: char) -> bool {
    matches!(
        c,
        '+' | '-'
            | '*'
            | '/'
            | '%'
            | '='
            | '<'
            | '>'
            | '!'
            | '&'
            | '|'
            | '^'
            | '~'
            | '?'
            | ':'
            | '.'
            | ','
            | ';'
            | '('
            | ')'
            | '{'
            | '}'
            | '['
            | ']'
            | '@'
    )
}

/// Returns `(char_index, kind)` boundaries for one line. The first entry is always `(0, _)`.
pub fn spans(line: &str, lang: &str, state: &mut State) -> Vec<(usize, Kind)> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = vec![(0, Kind::Plain)];

    if lang == "markdown" && line.trim_start().starts_with('#') {
        push_span(&mut out, 0, Kind::Preprocessor);
        return out;
    }
    if lang == "html" {
        return html_spans(line, state);
    }
    if lang == "css" {
        return css_spans(line, state);
    }

    let mut i = 0;
    if state.block_comment {
        if let Some(end) = find_seq(&chars, i, &['*', '/']) {
            i = end + 2;
            state.block_comment = false;
            push_span(&mut out, 0, Kind::Comment);
            push_span(&mut out, i, Kind::Plain);
        } else {
            push_span(&mut out, 0, Kind::Comment);
            return out;
        }
    }

    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();

        if c.is_whitespace() {
            i += 1;
            continue;
        }

        if c == '/' && next == Some('/') {
            push_span(&mut out, i, Kind::Comment);
            break;
        }
        if c == '-' && next == Some('-') && lang == "sql" {
            push_span(&mut out, i, Kind::Comment);
            break;
        }
        if c == '#' && matches!(lang, "python" | "shell" | "yaml" | "toml" | "ruby" | "ini") {
            push_span(&mut out, i, Kind::Comment);
            break;
        }
        if c == '/' && next == Some('*') {
            push_span(&mut out, i, Kind::Comment);
            if let Some(end) = find_seq(&chars, i + 2, &['*', '/']) {
                i = end + 2;
                push_span(&mut out, i, Kind::Plain);
            } else {
                state.block_comment = true;
                break;
            }
            continue;
        }

        if matches!(c, '"' | '\'' | '`') {
            let quote = c;
            push_span(&mut out, i, Kind::String);
            i += 1;
            while i < chars.len() {
                if chars[i] == '\\' {
                    i = (i + 2).min(chars.len());
                    continue;
                }
                if chars[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            push_span(&mut out, i, Kind::Plain);
            continue;
        }

        if c.is_ascii_digit() {
            push_span(&mut out, i, Kind::Number);
            i += 1;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '.' || chars[i] == '_')
            {
                i += 1;
            }
            push_span(&mut out, i, Kind::Plain);
            continue;
        }

        if c == '_' || c.is_alphabetic() {
            let start = i;
            i += 1;
            while i < chars.len() && (chars[i] == '_' || chars[i].is_alphanumeric()) {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let kind = classify(&word, &chars, i, lang);
            push_span(&mut out, start, kind);
            push_span(&mut out, i, Kind::Plain);
            continue;
        }

        if is_operator(c) {
            push_span(&mut out, i, Kind::Operator);
            i += 1;
            push_span(&mut out, i, Kind::Plain);
            continue;
        }

        i += 1;
    }

    out
}

/// Computes the highlight state at the start of every line in one pass.
pub fn entering_states(lines: &[Vec<char>], lang: &str) -> Vec<State> {
    let mut state = State::default();
    let mut states = Vec::with_capacity(lines.len());
    for line in lines {
        states.push(state.clone());
        let text: String = line.iter().collect();
        let _ = spans(&text, lang, &mut state);
    }
    states
}

fn starts_with_at(chars: &[char], at: usize, seq: &[char]) -> bool {
    at + seq.len() <= chars.len() && chars[at..at + seq.len()] == *seq
}

fn html_spans(line: &str, state: &mut State) -> Vec<(usize, Kind)> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = vec![(0, Kind::Plain)];
    let mut i = 0;

    if state.block_comment {
        if let Some(end) = find_seq(&chars, 0, &['-', '-', '>']) {
            i = end + 3;
            state.block_comment = false;
            push_span(&mut out, 0, Kind::Comment);
            push_span(&mut out, i, Kind::Plain);
        } else {
            push_span(&mut out, 0, Kind::Comment);
            return out;
        }
    }

    while i < chars.len() {
        if starts_with_at(&chars, i, &['<', '!', '-', '-']) {
            push_span(&mut out, i, Kind::Comment);
            if let Some(end) = find_seq(&chars, i + 4, &['-', '-', '>']) {
                i = end + 3;
                push_span(&mut out, i, Kind::Plain);
            } else {
                state.block_comment = true;
                break;
            }
            continue;
        }

        if chars[i] == '<' {
            push_span(&mut out, i, Kind::Operator);
            i += 1;
            if i < chars.len() && chars[i] == '/' {
                push_span(&mut out, i, Kind::Operator);
                i += 1;
            }
            if i < chars.len() && chars[i] == '!' {
                push_span(&mut out, i, Kind::Preprocessor);
                while i < chars.len() && chars[i] != '>' {
                    i += 1;
                }
                if i < chars.len() {
                    push_span(&mut out, i, Kind::Operator);
                    i += 1;
                }
                push_span(&mut out, i, Kind::Plain);
                continue;
            }

            let name_start = i;
            while i < chars.len()
                && (chars[i].is_alphanumeric() || matches!(chars[i], '-' | '_' | ':'))
            {
                i += 1;
            }
            if i > name_start {
                push_span(&mut out, name_start, Kind::Keyword);
                push_span(&mut out, i, Kind::Plain);
            }

            while i < chars.len() && chars[i] != '>' {
                let c = chars[i];
                if c.is_whitespace() {
                    i += 1;
                    continue;
                }
                if matches!(c, '/' | '=') {
                    push_span(&mut out, i, Kind::Operator);
                    i += 1;
                    push_span(&mut out, i, Kind::Plain);
                    continue;
                }
                if matches!(c, '"' | '\'') {
                    let quote = c;
                    push_span(&mut out, i, Kind::String);
                    i += 1;
                    while i < chars.len() && chars[i] != quote {
                        i += 1;
                    }
                    if i < chars.len() {
                        i += 1;
                    }
                    push_span(&mut out, i, Kind::Plain);
                    continue;
                }
                let attr_start = i;
                while i < chars.len()
                    && !chars[i].is_whitespace()
                    && !matches!(chars[i], '=' | '>' | '/')
                {
                    i += 1;
                }
                if i > attr_start {
                    push_span(&mut out, attr_start, Kind::Type);
                    push_span(&mut out, i, Kind::Plain);
                }
            }
            if i < chars.len() {
                push_span(&mut out, i, Kind::Operator);
                i += 1;
                push_span(&mut out, i, Kind::Plain);
            }
            continue;
        }

        if chars[i] == '&' {
            push_span(&mut out, i, Kind::Constant);
            i += 1;
            while i < chars.len() && chars[i] != ';' {
                i += 1;
            }
            if i < chars.len() {
                i += 1;
            }
            push_span(&mut out, i, Kind::Plain);
            continue;
        }

        i += 1;
    }
    out
}

fn css_spans(line: &str, state: &mut State) -> Vec<(usize, Kind)> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = vec![(0, Kind::Plain)];
    let mut i = 0;

    if state.block_comment {
        if let Some(end) = find_seq(&chars, 0, &['*', '/']) {
            i = end + 2;
            state.block_comment = false;
            push_span(&mut out, 0, Kind::Comment);
            push_span(&mut out, i, Kind::Plain);
        } else {
            push_span(&mut out, 0, Kind::Comment);
            return out;
        }
    }

    let mut in_body = false;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            push_span(&mut out, i, Kind::Comment);
            if let Some(end) = find_seq(&chars, i + 2, &['*', '/']) {
                i = end + 2;
                push_span(&mut out, i, Kind::Plain);
            } else {
                state.block_comment = true;
                break;
            }
            continue;
        }
        if c == '{' || c == '}' {
            push_span(&mut out, i, Kind::Operator);
            in_body = c == '{';
            i += 1;
            push_span(&mut out, i, Kind::Plain);
            continue;
        }
        if c == '@' {
            let start = i;
            i += 1;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '-') {
                i += 1;
            }
            push_span(&mut out, start, Kind::Preprocessor);
            push_span(&mut out, i, Kind::Plain);
            continue;
        }
        if !in_body {
            let start = i;
            while i < chars.len()
                && chars[i] != '{'
                && !(chars[i] == '/' && chars.get(i + 1) == Some(&'*'))
            {
                i += 1;
            }
            push_span(&mut out, start, Kind::Type);
            push_span(&mut out, i, Kind::Plain);
            continue;
        }
        if c == ':' || c == ';' {
            push_span(&mut out, i, Kind::Operator);
            i += 1;
            push_span(&mut out, i, Kind::Plain);
            continue;
        }
        if matches!(c, '"' | '\'') {
            let quote = c;
            push_span(&mut out, i, Kind::String);
            i += 1;
            while i < chars.len() && chars[i] != quote {
                i += 1;
            }
            if i < chars.len() {
                i += 1;
            }
            push_span(&mut out, i, Kind::Plain);
            continue;
        }
        if c.is_ascii_digit()
            || (c == '#' && chars.get(i + 1).is_some_and(|c| c.is_ascii_hexdigit()))
        {
            push_span(&mut out, i, Kind::Number);
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_hexdigit() || chars[i] == '.') {
                i += 1;
            }
            push_span(&mut out, i, Kind::Plain);
            continue;
        }
        let start = i;
        while i < chars.len() && (chars[i].is_alphanumeric() || matches!(chars[i], '-' | '_')) {
            i += 1;
        }
        if i > start {
            let mut j = i;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            let kind = if chars.get(j) == Some(&':') {
                Kind::Keyword
            } else {
                Kind::Plain
            };
            push_span(&mut out, start, kind);
            push_span(&mut out, i, Kind::Plain);
            continue;
        }
        push_span(&mut out, i, Kind::Operator);
        i += 1;
        push_span(&mut out, i, Kind::Plain);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_keyword_and_string() {
        let mut s = State::default();
        let got = spans("let x = \"hi\"; // note", "rust", &mut s);
        assert_eq!(got[0], (0, Kind::Keyword));
        assert!(got.contains(&(8, Kind::String)));
        assert!(got.contains(&(14, Kind::Comment)));
    }

    #[test]
    fn python_hash_comment() {
        let mut s = State::default();
        let got = spans("x = 1 # hello", "python", &mut s);
        assert!(got.contains(&(6, Kind::Comment)));
    }

    #[test]
    fn block_comment_state_carries() {
        let mut s = State::default();
        let _ = spans("/* open", "rust", &mut s);
        assert!(s.block_comment);
        let got = spans("still comment */ let x", "rust", &mut s);
        assert_eq!(got[0], (0, Kind::Comment));
        assert!(!s.block_comment);
    }

    #[test]
    fn html_tag_attribute_and_string() {
        let mut s = State::default();
        let got = spans("<p class=\"x\">hi</p>", "html", &mut s);
        assert!(got.contains(&(1, Kind::Keyword)));
        assert!(got.contains(&(3, Kind::Type)));
        assert!(got.contains(&(9, Kind::String)));
        assert!(got.contains(&(15, Kind::Operator)));
    }

    #[test]
    fn html_comment_and_doctype() {
        let mut s = State::default();
        assert!(spans("<!-- hi -->", "html", &mut s).contains(&(0, Kind::Comment)));
        assert!(spans("<!DOCTYPE html>", "html", &mut s).contains(&(1, Kind::Preprocessor)));
    }

    #[test]
    fn css_selector_and_property() {
        let mut s = State::default();
        let got = spans("body { color: red; }", "css", &mut s);
        assert!(got.contains(&(0, Kind::Type)));
        assert!(got.contains(&(7, Kind::Keyword)));
    }
}
