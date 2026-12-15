//! How the app looks, as the user chose it: day or night, which of the
//! top-level panels draw their border lines ([`PanelBorders`]), how the
//! panels' tabs are drawn ([`TabStyle`]), and whether a terminal's font
//! draws the icons. Every front end reads the
//! same [`Appearance`] and keeps it in one file between runs.
//!
//! This module draws nothing: the terminal UI turns an [`Appearance`] into
//! colors and border glyphs (`Theme::for_appearance` in
//! `aura-ui-widgets`). A new option is a new field here and in the
//! stored form below it, with a serde default, and the place in the
//! theme that reads it.
//!
//! ## File
//!
//! [`APPEARANCE_FILE`], JSON, in `AURA_HOME` (`~/.aura`): the choice is the
//! user's, not a project's, so the terminal and the desktop share it.
//! Every field is optional, so a file from an older or newer build still
//! reads.
//!
//! The borders are kept twice: `borders`, one flag per panel, and the
//! older `panel_borders`, one flag for them all, written as the main
//! panel's. A file with only `panel_borders` (from before the panels had
//! their own) sets every panel from it; a build from before reads
//! `panel_borders` and ignores `borders`.
//!
//! ## Failure modes
//!
//! A missing, unreadable, oversized or corrupt file reads as
//! [`Appearance::default`] (night, every border on, full tabs, no icon
//! font), which is how the app
//! looked before it had a choice. Saving writes a temporary file and
//! renames it over the old one, so a crash mid-write leaves the previous
//! choice, never half of one.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

mod borders;
mod tab_style;
#[cfg(test)]
mod tests;

pub use borders::{BorderPanel, PanelBorders};
pub use tab_style::TabStyle;

/// Name of the file in `AURA_HOME`.
pub const APPEARANCE_FILE: &str = "appearance.json";

/// Largest file read back; anything bigger is not one of ours.
const MAX_FILE_BYTES: u64 = 64 * 1024;

/// Light or dark.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    /// Light text on a dark background, the look the app always had
    #[default]
    #[serde(alias = "dark")]
    Night,
    /// Dark text on a light background
    #[serde(alias = "light")]
    Day,
}

impl ThemeMode {
    /// The mode `name` names, ignoring case: `night` or `dark`, `day` or
    /// `light`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "night" | "dark" => Some(Self::Night),
            "day" | "light" => Some(Self::Day),
            _ => None,
        }
    }

    /// The word the user sees and types for this mode.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Night => "night",
            Self::Day => "day",
        }
    }

    /// The other mode.
    #[must_use]
    pub const fn toggled(self) -> Self {
        match self {
            Self::Night => Self::Day,
            Self::Day => Self::Night,
        }
    }
}

/// What the user chose about how the app looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "StoredAppearance", into = "StoredAppearance")]
pub struct Appearance {
    /// Day or night
    pub mode: ThemeMode,
    /// Which top-level panels draw their border lines. Off, a panel's
    /// lines go blank but it keeps its size.
    pub borders: PanelBorders,
    /// How the panels' tabs are drawn: whole, only their bottom line, or
    /// with no lines and the shown one's label in the accent
    pub tab_style: TabStyle,
    /// Whether the terminal's font draws IBM Carbon's icons at their
    /// private-use codepoints (`aura_ui::icon::Icon::hosted`), so a
    /// terminal writes those instead of the plain glyphs. Off by default:
    /// most fonts have nothing there. The desktop draws the icons itself
    /// either way.
    pub icon_font: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            mode: ThemeMode::Night,
            borders: PanelBorders::default(),
            tab_style: TabStyle::Full,
            icon_font: false,
        }
    }
}

/// [`Appearance`] as its file holds it, with the single border flag of
/// older builds beside the per-panel ones (see the module's docs).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
struct StoredAppearance {
    mode: ThemeMode,
    /// One flag for every panel: what older builds read and wrote
    panel_borders: Option<bool>,
    icon_font: bool,
    borders: Option<PanelBorders>,
    tab_style: TabStyle,
}

impl From<StoredAppearance> for Appearance {
    fn from(stored: StoredAppearance) -> Self {
        let borders = stored
            .borders
            .unwrap_or_else(|| PanelBorders::all(stored.panel_borders.unwrap_or(true)));
        Self {
            mode: stored.mode,
            borders,
            tab_style: stored.tab_style,
            icon_font: stored.icon_font,
        }
    }
}

impl From<Appearance> for StoredAppearance {
    fn from(appearance: Appearance) -> Self {
        Self {
            mode: appearance.mode,
            panel_borders: Some(appearance.borders.main),
            icon_font: appearance.icon_font,
            borders: Some(appearance.borders),
            tab_style: appearance.tab_style,
        }
    }
}

impl Appearance {
    /// Where the appearance is kept in the directory `home` (`AURA_HOME`).
    #[must_use]
    pub fn file_in(home: &Path) -> PathBuf {
        home.join(APPEARANCE_FILE)
    }

    /// The appearance saved at `path`, or the default when there is none
    /// or it can't be read. Blocking: call it off an async runtime's
    /// worker threads.
    #[must_use]
    pub fn load(path: &Path) -> Self {
        read_capped(path).map_or_else(|_| Self::default(), |text| Self::parse(&text))
    }

    /// The appearance in `text`, or the default when it isn't one.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    /// Write the appearance to `path` for [`Self::load`], making its
    /// folder when there is none. Blocking, like [`Self::load`].
    ///
    /// # Errors
    ///
    /// Fails when the folder or file can't be written or moved into place.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text + "\n")?;
        std::fs::rename(&tmp, path)
    }
}

/// Where the appearance is kept, and what it was when last written: a
/// front end keeps the user's latest choice with [`Self::keep`] as often
/// as it likes, and only a change reaches the disk.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AppearanceFile {
    /// `None` keeps nothing: a demo, a test, or no home to keep it in
    path: Option<PathBuf>,
    saved: Appearance,
}

impl AppearanceFile {
    /// The appearance kept at `path`, read now; `None` keeps nothing and
    /// starts from the default.
    #[must_use]
    pub fn open(path: Option<PathBuf>) -> Self {
        let saved = path.as_deref().map(Appearance::load).unwrap_or_default();
        Self { path, saved }
    }

    /// A file at `path` already read as `saved`, for a front end that read
    /// it off its own thread.
    #[must_use]
    pub const fn with_saved(path: Option<PathBuf>, saved: Appearance) -> Self {
        Self { path, saved }
    }

    /// The appearance as last read or written.
    #[must_use]
    pub const fn appearance(&self) -> Appearance {
        self.saved
    }

    /// Where it is kept, if anywhere.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Write `now` when it differs from what was last written. Blocking:
    /// the file is a few bytes.
    ///
    /// A failed write is not tried again until the next change, so a
    /// caller that logs the error logs it once.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be written; see [`Appearance::save`].
    pub fn keep(&mut self, now: Appearance) -> io::Result<()> {
        if now == self.saved {
            return Ok(());
        }
        self.saved = now;
        match &self.path {
            Some(path) => now.save(path),
            None => Ok(()),
        }
    }
}

fn read_capped(path: &Path) -> io::Result<String> {
    let size = std::fs::metadata(path)?.len();
    if size > MAX_FILE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{size} bytes, more than {MAX_FILE_BYTES}"),
        ));
    }
    std::fs::read_to_string(path)
}
