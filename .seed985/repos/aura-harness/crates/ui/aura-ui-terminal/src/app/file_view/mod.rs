//! Read-only preview of a sandbox file, shown over the chat panel.
//!
//! Text is read into memory and highlighted, so it is capped: a text
//! file over [`MAX_PREVIEW_BYTES`] shows its first part, cut on a line,
//! and says how much of it that is. Media (video, audio, images, 3D
//! models; `media`) is never read whole: the view shows what it is and
//! hands it to the system's player, which streams it from disk, so a
//! media file of any size opens.

mod media;
mod mp4;
mod play;

pub(crate) use play::is_play_key;

pub use media::{action, MediaFile, MediaFormat, MediaKind};

use super::vim::{Outcome, Screen, Vim};
use crate::components::syntax::{syntax_for_path, syntax_for_token, HighlightCache};
use crossterm::event::KeyEvent;
use std::io::Read;
use std::path::{Path, PathBuf};
use syntect::parsing::SyntaxReference;

/// Most text read into the view; a bigger text file shows its first part.
pub(crate) const MAX_PREVIEW_BYTES: u64 = 1024 * 1024;

/// Bytes checked for NUL when deciding whether a file is binary.
const BINARY_SNIFF_BYTES: usize = 8 * 1024;

/// What a file of another machine shows until it is read.
const READING_NOTE: &str = "Reading it from the machine…";

/// What the preview shows for a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileBody {
    /// UTF-8 text.
    Text(String),
    /// Why the content is not shown (binary, unreadable).
    Note(String),
    /// A video, sound, image or model: what it is, not its bytes.
    Media(MediaFile),
}

/// A sandbox file opened for viewing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileView {
    /// Absolute path of the file.
    pub path: PathBuf,
    /// Path shown in the title, relative to the sandbox root when inside it.
    pub title: String,
    /// File content or a note explaining why it is not shown.
    pub body: FileBody,
    /// Cursor and vim normal-mode state.
    pub vim: Vim,
    /// Number shown in the gutter for the first line (1 for whole files,
    /// the start line for a slice a tool read).
    pub first_line: usize,
    /// Highlighting to use instead of the one the path's extension picks.
    pub language: Option<String>,
    /// Highlighted lines computed so far; resets itself when the body or
    /// syntax it was built for changes.
    pub(crate) highlight: HighlightCache,
    /// The whole file's size when the body is only its first part.
    pub cut_from: Option<u64>,
}

impl FileView {
    /// Read `path` for viewing, titling it relative to `root`.
    #[must_use]
    pub fn load(path: &Path, root: Option<&Path>) -> Self {
        let (body, cut_from) = read_body(path);
        let mut view = Self::titled(path, root, body);
        view.cut_from = cut_from.filter(|_| matches!(view.body, FileBody::Text(_)));
        view
    }

    /// `path` on another machine, titled relative to `root` there, when
    /// it is media: it is not asked of the machine as text, and the view
    /// says it plays from where it is kept. `None` for any other file.
    #[must_use]
    pub fn remote_media(path: &Path, root: Option<&Path>) -> Option<Self> {
        let kind = MediaFormat::of_path(path)?.kind();
        let note = format!(
            "{} on the agent's cloud machine. It plays here once it is kept in Aura's media store.",
            kind.label()
        );
        Some(Self::titled(path, root, FileBody::Note(note)))
    }

    /// The media file the view shows, if it shows one.
    #[must_use]
    pub const fn media(&self) -> Option<&MediaFile> {
        match &self.body {
            FileBody::Media(media) => Some(media),
            _ => None,
        }
    }

    /// `path` on another machine, titled relative to `root` there, while
    /// it is read.
    #[must_use]
    pub fn reading(path: &Path, root: Option<&Path>) -> Self {
        Self::titled(path, root, FileBody::Note(READING_NOTE.to_string()))
    }

    /// `path` on another machine, titled relative to `root` there, as
    /// read: its `text`, or why it could not be read.
    #[must_use]
    pub fn read(path: &Path, root: Option<&Path>, text: Result<String, String>) -> Self {
        let mut cut_from = None;
        let body = match text {
            Ok(text) => {
                let size = text.len() as u64;
                cut_from = (size > MAX_PREVIEW_BYTES).then_some(size);
                body_of(text.into_bytes())
            }
            Err(e) => FileBody::Note(format!("Cannot read file: {e}")),
        };
        let mut view = Self::titled(path, root, body);
        view.cut_from = cut_from.filter(|_| matches!(view.body, FileBody::Text(_)));
        view
    }

    /// Whether the view waits for its file to be read on another machine.
    #[must_use]
    pub fn is_reading(&self) -> bool {
        matches!(&self.body, FileBody::Note(note) if note == READING_NOTE)
    }

    /// `text` shown as a document titled `title`, read only: what a queued
    /// entry says in full.
    #[must_use]
    pub(crate) fn document(path: &Path, title: String, text: String) -> Self {
        let mut view = Self::titled(path, None, FileBody::Text(text));
        view.title = title;
        view
    }

    fn titled(path: &Path, root: Option<&Path>, body: FileBody) -> Self {
        let title = root
            .and_then(|root| path.strip_prefix(root).ok())
            .filter(|rel| !rel.as_os_str().is_empty())
            .unwrap_or(path)
            .display()
            .to_string();
        Self {
            path: path.to_path_buf(),
            title,
            body,
            vim: Vim::default(),
            first_line: 1,
            language: None,
            highlight: HighlightCache::default(),
            cut_from: None,
        }
    }

    /// Text that is not read from disk (a tool's output), titled `title`
    /// and highlighted as `language`, numbered from `first_line`.
    #[must_use]
    pub fn snapshot(title: &str, text: &str, language: &str, first_line: usize) -> Self {
        Self {
            path: PathBuf::from(title),
            title: title.to_string(),
            body: FileBody::Text(text.to_string()),
            vim: Vim::default(),
            first_line: first_line.max(1),
            language: Some(language.to_string()),
            highlight: HighlightCache::default(),
            cut_from: None,
        }
    }

    /// Put the cursor on 0-based `line` and show it at the top.
    pub fn jump_to(&mut self, line: usize) {
        let lines = self.body.lines();
        self.vim.jump_to(line, &lines);
    }

    /// Apply a vim key to the cursor and the view's `scroll`.
    pub fn handle_key(&mut self, key: KeyEvent, scroll: &mut usize, screen: Screen) -> Outcome {
        let lines = self.body.lines();
        self.vim.handle_key(key, &lines, scroll, screen)
    }

    /// Lowercased file extension, used to pick syntax highlighting.
    #[must_use]
    pub fn extension(&self) -> String {
        if let Some(language) = &self.language {
            return language.clone();
        }
        self.path
            .extension()
            .map(|ext| ext.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    }

    /// The syntax the body is highlighted as: the explicit language when
    /// it names one, else what the file name, extension or first line
    /// suggests (plain text when nothing matches).
    pub(crate) fn syntax(&self) -> &'static SyntaxReference {
        if let Some(syntax) = self.language.as_deref().and_then(syntax_for_token) {
            return syntax;
        }
        let first_line = match &self.body {
            FileBody::Text(text) => text.lines().next().unwrap_or_default(),
            FileBody::Note(_) | FileBody::Media(_) => "",
        };
        syntax_for_path(&self.path, first_line)
    }
}

impl FileBody {
    /// Lines the cursor moves over; a note or media has none.
    #[must_use]
    pub fn lines(&self) -> Vec<&str> {
        match self {
            Self::Text(text) => text.lines().collect(),
            Self::Note(_) | Self::Media(_) => Vec::new(),
        }
    }
}

/// What the preview shows of the file at `path`, and its whole size when
/// that is only its first part: media by what it is, never read whole;
/// text up to [`MAX_PREVIEW_BYTES`].
fn read_body(path: &Path) -> (FileBody, Option<u64>) {
    let size = match std::fs::metadata(path) {
        Ok(meta) => meta.len(),
        Err(e) => return (FileBody::Note(format!("Cannot read file: {e}")), None),
    };
    if let Some(media) = media::probe(path, size) {
        return (FileBody::Media(media), None);
    }
    let mut bytes = Vec::new();
    let read = std::fs::File::open(path)
        .and_then(|file| file.take(MAX_PREVIEW_BYTES).read_to_end(&mut bytes));
    if let Err(e) = read {
        return (FileBody::Note(format!("Cannot read file: {e}")), None);
    }
    if size <= MAX_PREVIEW_BYTES {
        return (body_of(bytes), None);
    }
    (first_part(bytes, size), Some(size))
}

/// What the preview shows of a file holding `bytes`.
fn body_of(bytes: Vec<u8>) -> FileBody {
    let size = bytes.len();
    if u64::try_from(size).unwrap_or(u64::MAX) > MAX_PREVIEW_BYTES {
        return first_part(bytes, size as u64);
    }
    if is_binary(&bytes) {
        return binary(size as u64);
    }
    match String::from_utf8(bytes) {
        Ok(text) => FileBody::Text(text),
        Err(e) => binary(e.as_bytes().len() as u64),
    }
}

/// The first part, `head`, of a text file `size` bytes long, cut after
/// its last whole line; a note when it is binary.
fn first_part(mut head: Vec<u8>, size: u64) -> FileBody {
    head.truncate(usize::try_from(MAX_PREVIEW_BYTES).unwrap_or(usize::MAX));
    if is_binary(&head) {
        return binary(size);
    }
    // A character cut by the limit ends the part; one invalid before it
    // makes it binary.
    let valid = match std::str::from_utf8(&head) {
        Ok(_) => head.len(),
        Err(e) if e.error_len().is_none() => e.valid_up_to(),
        Err(_) => return binary(size),
    };
    head.truncate(valid);
    if let Some(newline) = head.iter().rposition(|b| *b == b'\n') {
        head.truncate(newline + 1);
    }
    match String::from_utf8(head) {
        Ok(text) => FileBody::Text(text),
        Err(_) => binary(size),
    }
}

/// Whether `bytes` holds a NUL near its start.
fn is_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(BINARY_SNIFF_BYTES)].contains(&0)
}

fn binary(size: u64) -> FileBody {
    FileBody::Note(format!("Binary file ({size} bytes)"))
}

#[cfg(test)]
mod tests;
