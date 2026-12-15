//! textcat's `settings.json`: versioned, read field by field so a newer
//! or older version still gives what it has.

use crate::error::{io, ImportError};
use aura_core_notes::settings::{MarkdownMode, NotesSettings};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// What textcat's settings hold that Notes uses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextcatSettings {
    /// The root folders, in textcat's order
    pub roots: Vec<PathBuf>,
    /// Folders open in textcat's explorer
    pub expanded: Vec<PathBuf>,
    /// The note open last
    pub last_open_file: Option<PathBuf>,
    /// The editor and assistant settings, as the Notes area holds them
    pub notes: NotesSettings,
    /// The settings file's `version`
    pub version: Option<u64>,
}

/// Read `path`.
///
/// # Errors
/// [`ImportError::Io`] or [`ImportError::Settings`].
pub fn read(path: &Path) -> Result<TextcatSettings, ImportError> {
    let bytes = std::fs::read(path).map_err(io("reading", path))?;
    let json: Value = serde_json::from_slice(&bytes).map_err(|source| ImportError::Settings {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(from_json(&json))
}

fn from_json(json: &Value) -> TextcatSettings {
    let workspace = &json["workspace"];
    let mut notes = NotesSettings::default();
    let editor = &json["editor"];
    if let Some(size) = number(&editor["font_size"]) {
        notes.editor.font_size = u16::try_from(size).unwrap_or(notes.editor.font_size);
    }
    if let Some(size) = number(&editor["tab_size"]) {
        notes.editor.tab_size = u8::try_from(size).unwrap_or(notes.editor.tab_size);
    }
    if let Some(mode) = editor["markdown_mode"].as_str() {
        notes.editor.markdown_mode =
            if mode.to_ascii_lowercase().contains("source") || mode.eq_ignore_ascii_case("raw") {
                MarkdownMode::Source
            } else {
                MarkdownMode::LivePreview
            };
    }
    if let Some(toolbar) = editor["toolbar"].as_bool() {
        notes.editor.toolbar = toolbar;
    }
    let ai = &json["ai"];
    notes.sidekick.model = ai["model"].as_str().map(str::to_owned);
    if let Some(max) = number(&ai["max_tokens"]) {
        notes.sidekick.max_tokens = u32::try_from(max).unwrap_or(notes.sidekick.max_tokens);
    }
    notes.sidekick.edit_by_default = ai["file_control"].as_bool().unwrap_or(false);
    TextcatSettings {
        roots: paths(&workspace["roots"]),
        expanded: paths(&workspace["expanded"]),
        last_open_file: workspace["last_open_file"].as_str().map(PathBuf::from),
        notes,
        version: number(&json["version"]),
    }
}

fn number(value: &Value) -> Option<u64> {
    value.as_u64()
}

/// A list of paths: strings, or objects with a `path`.
fn paths(value: &Value) -> Vec<PathBuf> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().or_else(|| item["path"].as_str()))
        .map(PathBuf::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_known_field_is_read() {
        let json = serde_json::json!({
            "version": 3,
            "theme": "dark",
            "workspace": {
                "roots": ["/n/notes", {"path": "/n/work"}],
                "expanded": ["/n/notes/a"],
                "last_open_file": "/n/notes/a/x.md"
            },
            "editor": {"markdown_mode": "source", "font_size": 17, "tab_size": 2, "toolbar": false},
            "ai": {"model": "claude-sonnet-4-5", "file_control": true, "max_tokens": 2048},
            "sync": {"links": [], "device_id": "d1"}
        });
        let got = from_json(&json);
        assert_eq!(
            got.roots,
            [PathBuf::from("/n/notes"), PathBuf::from("/n/work")]
        );
        assert_eq!(got.last_open_file, Some(PathBuf::from("/n/notes/a/x.md")));
        assert_eq!(got.notes.editor.font_size, 17);
        assert_eq!(got.notes.editor.markdown_mode, MarkdownMode::Source);
        assert!(!got.notes.editor.toolbar);
        assert_eq!(
            got.notes.sidekick.model.as_deref(),
            Some("claude-sonnet-4-5")
        );
        assert_eq!(got.notes.sidekick.max_tokens, 2048);
        assert!(got.notes.sidekick.edit_by_default);
        assert_eq!(got.version, Some(3));
    }

    #[test]
    fn an_empty_file_gives_the_defaults() {
        let got = from_json(&serde_json::json!({}));
        assert!(got.roots.is_empty());
        assert_eq!(got.notes, NotesSettings::default());
    }
}
