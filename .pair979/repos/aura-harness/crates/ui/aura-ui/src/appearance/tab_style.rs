//! How the app's panel tabs are drawn: the whole box, only its bottom
//! line, or no lines at all.

use serde::{Deserialize, Serialize};

/// How a panel bar draws its tabs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", from = "StoredTabStyle")]
pub enum TabStyle {
    /// Each tab outlined, the shown one in the accent: the look the app
    /// always had. A style from a newer build reads as this one.
    #[default]
    Full,
    /// Only each tab's bottom line, the shown one's in the accent
    Bottom,
    /// No lines; the shown tab's label takes the accent
    #[serde(rename = "none")]
    Borderless,
}

impl TabStyle {
    /// Every style, in the order a settings page steps through them.
    pub const ALL: [Self; 3] = [Self::Full, Self::Bottom, Self::Borderless];

    /// The name the user sees for the style.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Full => "Full",
            Self::Bottom => "Bottom border",
            Self::Borderless => "None",
        }
    }

    /// The style after this one, the first after the last.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Full => Self::Bottom,
            Self::Bottom => Self::Borderless,
            Self::Borderless => Self::Full,
        }
    }

    /// The style before this one, the last before the first.
    #[must_use]
    pub const fn previous(self) -> Self {
        match self {
            Self::Full => Self::Borderless,
            Self::Bottom => Self::Full,
            Self::Borderless => Self::Bottom,
        }
    }

    /// Whether a tab's box is drawn whole, as it always was.
    #[must_use]
    pub const fn is_full(self) -> bool {
        matches!(self, Self::Full)
    }
}

/// [`TabStyle`] as a file holds it, with a place for a style this build
/// doesn't know, so it reads as [`TabStyle::Full`] and the rest of the
/// file still reads.
#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum StoredTabStyle {
    Full,
    Bottom,
    None,
    #[serde(other)]
    Unknown,
}

impl From<StoredTabStyle> for TabStyle {
    fn from(stored: StoredTabStyle) -> Self {
        match stored {
            StoredTabStyle::Full | StoredTabStyle::Unknown => Self::Full,
            StoredTabStyle::Bottom => Self::Bottom,
            StoredTabStyle::None => Self::Borderless,
        }
    }
}
