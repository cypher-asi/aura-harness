//! What a file in a root is: its kind, how its lines end and whether it
//! can be edited. A text file round-trips byte for byte: the editor works
//! on text with `\n` line endings, and [`LineEnding::restore`] puts the
//! file's own endings and final newline back when it is written.

use crate::path::NotePath;
use serde::{Deserialize, Serialize};

/// How many leading bytes are looked at to tell text from binary.
const SNIFF_BYTES: usize = 8 * 1024;

/// What a file holds, from its name and its first bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    /// A note: `.md` and its kin
    Markdown,
    /// Text that isn't Markdown or code (`.txt`, no extension)
    PlainText,
    /// Source code, shown as text
    Code,
    /// Anything that isn't UTF-8 text; opens read-only
    Binary,
}

impl FileKind {
    /// The kind of `path` holding `head`, the file's first bytes (or all
    /// of them).
    #[must_use]
    pub fn detect(path: &NotePath, head: &[u8]) -> Self {
        if looks_binary(head) {
            return Self::Binary;
        }
        if path.is_markdown() {
            return Self::Markdown;
        }
        match path.extension().as_deref() {
            None | Some("txt" | "text" | "log") => Self::PlainText,
            Some(ext) if CODE_EXTENSIONS.contains(&ext) => Self::Code,
            Some(_) => Self::PlainText,
        }
    }

    /// Whether the editor may open it as text.
    #[must_use]
    pub const fn is_text(self) -> bool {
        !matches!(self, Self::Binary)
    }
}

const CODE_EXTENSIONS: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "py", "go", "c", "h", "cpp", "hpp", "java", "kt", "swift",
    "rb", "sh", "toml", "yaml", "yml", "json", "css", "html", "sql", "lua", "zig",
];

/// Whether `head` is not UTF-8 text: it holds a NUL, or bytes that don't
/// decode (a code point cut at the sniff limit is still text).
#[must_use]
pub fn looks_binary(head: &[u8]) -> bool {
    let head = &head[..head.len().min(SNIFF_BYTES)];
    if head.contains(&0) {
        return true;
    }
    match std::str::from_utf8(head) {
        Ok(_) => false,
        Err(err) => err.error_len().is_some(),
    }
}

/// How a text file's lines end.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineEnding {
    /// `\n`
    #[default]
    Lf,
    /// `\r\n`
    CrLf,
}

impl LineEnding {
    /// The ending of `text`'s first line; `\n` when it has one line.
    #[must_use]
    pub fn detect(text: &str) -> Self {
        match text.find('\n') {
            Some(at) if at > 0 && text.as_bytes().get(at - 1) == Some(&b'\r') => Self::CrLf,
            _ => Self::Lf,
        }
    }

    /// `text` with every `\r\n` made `\n`, as the editor holds it.
    #[must_use]
    pub fn normalize(text: &str) -> String {
        text.replace("\r\n", "\n")
    }

    /// The editor's `text` back in this ending, ending with a newline
    /// exactly when `trailing_newline`.
    #[must_use]
    pub fn restore(self, text: &str, trailing_newline: bool) -> String {
        let body = text.strip_suffix('\n').unwrap_or(text);
        let mut out = match self {
            Self::Lf => body.to_owned(),
            Self::CrLf => body.replace('\n', "\r\n"),
        };
        if trailing_newline {
            out.push_str(self.as_str());
        }
        out
    }

    /// The ending's characters.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
        }
    }
}

/// What is known of a file without holding its body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMeta {
    /// Where it is in its root
    pub path: NotePath,
    /// Its file name
    pub name: String,
    /// What it holds
    pub kind: FileKind,
    /// How its lines end
    pub line_ending: LineEnding,
    /// Whether it ends with a newline
    pub trailing_newline: bool,
    /// Whether it can't be written: binary, or not writable on disk
    pub read_only: bool,
    /// Its size on disk
    pub byte_len: u64,
}

impl FileMeta {
    /// The meta of `path` whose whole content is `bytes`; `writable` is
    /// what the file system says.
    #[must_use]
    pub fn of(path: NotePath, bytes: &[u8], writable: bool) -> Self {
        let kind = FileKind::detect(&path, bytes);
        let text = std::str::from_utf8(bytes).unwrap_or_default();
        Self {
            name: path.file_name().to_owned(),
            path,
            kind,
            line_ending: LineEnding::detect(text),
            trailing_newline: text.ends_with('\n'),
            read_only: !writable || !kind.is_text(),
            byte_len: bytes.len() as u64,
        }
    }
}

/// A file's content as the editor gets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FileBody {
    /// Text, with `\n` line endings
    Text {
        /// The text
        text: String,
    },
    /// Not text: only its size is given
    Binary {
        /// Its size
        byte_len: u64,
    },
}

impl FileBody {
    /// The body of a file whose meta is `meta` and content `bytes`.
    #[must_use]
    pub fn of(meta: &FileMeta, bytes: &[u8]) -> Self {
        match std::str::from_utf8(bytes) {
            Ok(text) if meta.kind.is_text() => Self::Text {
                text: LineEnding::normalize(text),
            },
            _ => Self::Binary {
                byte_len: bytes.len() as u64,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(p: &str) -> NotePath {
        NotePath::new(p).unwrap()
    }

    #[test]
    fn kinds_come_from_the_name_unless_the_bytes_are_binary() {
        for (name, head, kind) in [
            ("a.md", &b"# hi"[..], FileKind::Markdown),
            ("a.txt", b"hi", FileKind::PlainText),
            ("README", b"hi", FileKind::PlainText),
            ("a.rs", b"fn main() {}", FileKind::Code),
            ("a.md", b"\0\x01", FileKind::Binary),
            ("a.png", b"\x89PNG\r\n\x1a\n\xff", FileKind::Binary),
            ("a.weird", b"text", FileKind::PlainText),
        ] {
            assert_eq!(FileKind::detect(&path(name), head), kind, "{name}");
        }
    }

    #[test]
    fn a_code_point_cut_at_the_sniff_limit_is_still_text() {
        let mut head = vec![b'a'; SNIFF_BYTES - 1];
        head.extend_from_slice("é".as_bytes());
        assert!(!looks_binary(&head));
    }

    #[test]
    fn text_round_trips_byte_for_byte() {
        for original in [
            "a\nb\n",
            "a\r\nb\r\n",
            "a\r\nb",
            "no newline",
            "",
            "\n",
            "mixed\r\nends\n",
        ] {
            let meta = FileMeta::of(path("n.md"), original.as_bytes(), true);
            let FileBody::Text { text } = FileBody::of(&meta, original.as_bytes()) else {
                panic!("not text");
            };
            let back = meta.line_ending.restore(&text, meta.trailing_newline);
            if original == "mixed\r\nends\n" {
                assert_eq!(
                    back, "mixed\r\nends\r\n",
                    "mixed files take their first ending"
                );
            } else {
                assert_eq!(back, original);
            }
        }
    }

    #[test]
    fn binary_and_unwritable_files_are_read_only() {
        let meta = FileMeta::of(path("a.bin"), b"\0\0", true);
        assert!(meta.read_only);
        assert_eq!(
            FileBody::of(&meta, b"\0\0"),
            FileBody::Binary { byte_len: 2 }
        );
        assert!(FileMeta::of(path("a.md"), b"x", false).read_only);
        assert!(!FileMeta::of(path("a.md"), b"x", true).read_only);
    }

    #[test]
    fn meta_round_trips_through_serde() {
        let meta = FileMeta::of(path("w/a.md"), b"x\r\n", true);
        let json = serde_json::to_string(&meta).unwrap();
        assert_eq!(serde_json::from_str::<FileMeta>(&json).unwrap(), meta);
    }
}
