//! The Notes area of Settings: textcat's editor and assistant settings,
//! kept by Aura. Your roots are Aura's own list (`aura-store-notes`'s
//! `Roots`); the theme and model picker are Aura's.

use serde::{Deserialize, Serialize};

/// How the editor shows Markdown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkdownMode {
    /// Markers hidden, styled as you type (textcat's default)
    #[default]
    LivePreview,
    /// The raw source (Ctrl+Shift+M)
    Source,
}

/// The editor's settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorSettings {
    /// Text size, in points
    pub font_size: u16,
    /// Columns a tab takes
    pub tab_size: u8,
    /// Live preview or source
    pub markdown_mode: MarkdownMode,
    /// Whether the selection toolbar shows
    pub toolbar: bool,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            font_size: 15,
            tab_size: 4,
            markdown_mode: MarkdownMode::LivePreview,
            toolbar: true,
        }
    }
}

/// The sidekick's defaults for new chats.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SidekickSettings {
    /// The model new chats start on; `None` is Aura's default model
    pub model: Option<String>,
    /// The longest reply, in tokens
    pub max_tokens: u32,
    /// Whether a note the sidekick hasn't been told about may be edited
    /// (the per-note switch starts here; textcat's `file_control`)
    pub edit_by_default: bool,
}

impl Default for SidekickSettings {
    fn default() -> Self {
        Self {
            model: None,
            max_tokens: 4096,
            edit_by_default: false,
        }
    }
}

/// Everything in the Notes area of Settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotesSettings {
    /// The editor
    pub editor: EditorSettings,
    /// The sidekick
    pub sidekick: SidekickSettings,
    /// Whether textcat's roots were offered on first run (so the offer
    /// shows once)
    pub textcat_offered: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_textcats() {
        let settings = NotesSettings::default();
        assert_eq!(settings.editor.font_size, 15);
        assert_eq!(settings.editor.tab_size, 4);
        assert_eq!(settings.sidekick.max_tokens, 4096);
        assert!(!settings.sidekick.edit_by_default);
    }

    #[test]
    fn missing_fields_take_defaults() {
        let settings: NotesSettings =
            serde_json::from_str(r#"{"editor":{"font_size":18}}"#).unwrap();
        assert_eq!(settings.editor.font_size, 18);
        assert_eq!(settings.editor.tab_size, 4);
        let json = serde_json::to_string(&settings).unwrap();
        assert_eq!(
            serde_json::from_str::<NotesSettings>(&json).unwrap(),
            settings
        );
    }
}
