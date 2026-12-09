//! Where a note is: a root the user added ([`RootId`]) and a path inside
//! it ([`NotePath`]). Both are checked where they come in, so a path from
//! the UI, a tool call or a watcher event can't reach outside its root.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Longest note path, in bytes.
pub const MAX_PATH_LEN: usize = 1024;
/// Longest root id, in bytes.
pub const MAX_ROOT_ID_LEN: usize = 64;

/// Why a string is no root id or note path.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    /// Empty, or only separators.
    #[error("the path is empty")]
    Empty,
    /// Over [`MAX_PATH_LEN`] (or [`MAX_ROOT_ID_LEN`]) bytes.
    #[error("the path is longer than {0} bytes")]
    TooLong(usize),
    /// Starts at the file system's root or a drive (`/x`, `C:x`, `\x`).
    #[error("{0:?} is absolute; a note path is relative to its root")]
    Absolute(String),
    /// Holds `.` or `..` as a component, which could leave the root.
    #[error("{0:?} names `.` or `..`")]
    DotComponent(String),
    /// Holds a backslash, a NUL or another control character.
    #[error("{0:?} holds a character a note path can't")]
    BadChar(String),
    /// A root id outside `[a-z0-9-]`.
    #[error("{0:?} is not a root id (lowercase letters, digits and '-')")]
    BadRootId(String),
}

/// A root the user added to Notes: a folder its notes live in. The id is
/// Aura's own name for it, stable across renames of the folder.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RootId(String);

impl RootId {
    /// `id` as a root id.
    ///
    /// # Errors
    /// [`PathError::Empty`], [`PathError::TooLong`] or
    /// [`PathError::BadRootId`].
    pub fn new(id: impl Into<String>) -> Result<Self, PathError> {
        let id = id.into();
        if id.is_empty() {
            return Err(PathError::Empty);
        }
        if id.len() > MAX_ROOT_ID_LEN {
            return Err(PathError::TooLong(MAX_ROOT_ID_LEN));
        }
        let fine = id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !fine {
            return Err(PathError::BadRootId(id));
        }
        Ok(Self(id))
    }

    /// The id.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for RootId {
    type Error = PathError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<RootId> for String {
    fn from(value: RootId) -> Self {
        value.0
    }
}

impl fmt::Display for RootId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A file or folder inside a root: relative, `/`-separated, with no
/// empty, `.` or `..` component.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct NotePath(String);

impl NotePath {
    /// `path` checked as a note path. Repeated and trailing `/` are
    /// folded away (`a//b/` is `a/b`).
    ///
    /// # Errors
    /// Any [`PathError`] but [`PathError::BadRootId`].
    pub fn new(path: &str) -> Result<Self, PathError> {
        if path.len() > MAX_PATH_LEN {
            return Err(PathError::TooLong(MAX_PATH_LEN));
        }
        if path.starts_with('/') || has_drive(path) {
            return Err(PathError::Absolute(path.to_owned()));
        }
        if path.chars().any(|c| c == '\\' || c.is_control()) {
            return Err(PathError::BadChar(path.to_owned()));
        }
        let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        if parts.is_empty() {
            return Err(PathError::Empty);
        }
        if parts.iter().any(|part| *part == "." || *part == "..") {
            return Err(PathError::DotComponent(path.to_owned()));
        }
        Ok(Self(parts.join("/")))
    }

    /// The path, `/`-separated.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Its components, outermost first.
    pub fn components(&self) -> impl Iterator<Item = &str> {
        self.0.split('/')
    }

    /// The last component: the file or folder's name.
    #[must_use]
    pub fn file_name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or(&self.0)
    }

    /// The name without its extension (`notes/Plan.md` is `Plan`).
    #[must_use]
    pub fn stem(&self) -> &str {
        let name = self.file_name();
        match name.rfind('.') {
            Some(0) | None => name,
            Some(dot) => &name[..dot],
        }
    }

    /// The extension, lowercase, without the dot.
    #[must_use]
    pub fn extension(&self) -> Option<String> {
        let name = self.file_name();
        match name.rfind('.') {
            Some(0) | None => None,
            Some(dot) => Some(name[dot + 1..].to_ascii_lowercase()),
        }
    }

    /// The folder it is in; `None` at the root.
    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        self.0
            .rfind('/')
            .map(|slash| Self(self.0[..slash].to_owned()))
    }

    /// `name` inside this folder.
    ///
    /// # Errors
    /// When `name` isn't one component that makes a valid path.
    pub fn join(&self, name: &str) -> Result<Self, PathError> {
        if name.contains('/') {
            return Err(PathError::BadChar(name.to_owned()));
        }
        Self::new(&format!("{}/{name}", self.0))
    }

    /// `name` at the top of a root.
    ///
    /// # Errors
    /// When `name` isn't one valid component.
    pub fn top(name: &str) -> Result<Self, PathError> {
        if name.contains('/') {
            return Err(PathError::BadChar(name.to_owned()));
        }
        Self::new(name)
    }

    /// The same folder with the last component renamed to `name`.
    ///
    /// # Errors
    /// When `name` isn't one valid component.
    pub fn with_file_name(&self, name: &str) -> Result<Self, PathError> {
        match self.parent() {
            Some(parent) => parent.join(name),
            None => Self::top(name),
        }
    }

    /// Whether `self` is `other` or inside it.
    #[must_use]
    pub fn starts_with(&self, other: &Self) -> bool {
        self.0 == other.0
            || (self.0.starts_with(&other.0) && self.0.as_bytes().get(other.0.len()) == Some(&b'/'))
    }

    /// Whether it names a Markdown file by its extension.
    #[must_use]
    pub fn is_markdown(&self) -> bool {
        matches!(
            self.extension().as_deref(),
            Some("md" | "markdown" | "mdown" | "mkd")
        )
    }
}

impl TryFrom<String> for NotePath {
    type Error = PathError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(&value)
    }
}

impl From<NotePath> for String {
    fn from(value: NotePath) -> Self {
        value.0
    }
}

impl fmt::Display for NotePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A note in a root: what the UI, the tools and the stores pass around.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct NoteRef {
    /// The root it is in
    pub root: RootId,
    /// Where in the root
    pub path: NotePath,
}

impl NoteRef {
    /// `path` in `root`.
    #[must_use]
    pub const fn new(root: RootId, path: NotePath) -> Self {
        Self { root, path }
    }

    /// `root:path` read back.
    ///
    /// # Errors
    /// When there is no `:` or either half is invalid.
    pub fn parse(text: &str) -> Result<Self, PathError> {
        let (root, path) = text.split_once(':').ok_or(PathError::Empty)?;
        Ok(Self::new(RootId::new(root)?, NotePath::new(path)?))
    }
}

impl fmt::Display for NoteRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.root, self.path)
    }
}

fn has_drive(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_that_stay_inside_their_root_are_accepted_and_folded() {
        for (input, folded) in [
            ("a.md", "a.md"),
            ("work/plan.md", "work/plan.md"),
            ("work//plan.md/", "work/plan.md"),
            ("Ünïcode/ノート.md", "Ünïcode/ノート.md"),
            ("a..b/c.md", "a..b/c.md"),
        ] {
            assert_eq!(NotePath::new(input).unwrap().as_str(), folded, "{input}");
        }
    }

    #[test]
    fn paths_that_could_leave_their_root_are_refused() {
        for input in [
            "",
            "/",
            "/etc/passwd",
            "../up.md",
            "a/../../b",
            "a/./b",
            "C:x",
            "a\\b",
            "a\0b",
        ] {
            assert!(NotePath::new(input).is_err(), "{input:?} was accepted");
        }
        assert!(NotePath::new(&"a".repeat(MAX_PATH_LEN + 1)).is_err());
    }

    #[test]
    fn names_stems_extensions_and_parents() {
        let path = NotePath::new("work/Plan.v2.MD").unwrap();
        assert_eq!(path.file_name(), "Plan.v2.MD");
        assert_eq!(path.stem(), "Plan.v2");
        assert_eq!(path.extension().as_deref(), Some("md"));
        assert!(path.is_markdown());
        assert_eq!(path.parent().unwrap().as_str(), "work");
        assert_eq!(path.with_file_name("x.md").unwrap().as_str(), "work/x.md");
        assert!(NotePath::new(".hidden").unwrap().extension().is_none());
        assert!(NotePath::new("top.md").unwrap().parent().is_none());
    }

    #[test]
    fn starts_with_matches_whole_components_only() {
        let folder = NotePath::new("work").unwrap();
        assert!(NotePath::new("work/a.md").unwrap().starts_with(&folder));
        assert!(folder.starts_with(&folder));
        assert!(!NotePath::new("workshop/a.md").unwrap().starts_with(&folder));
    }

    #[test]
    fn root_ids_are_lowercase_slugs() {
        assert!(RootId::new("notes-1").is_ok());
        for bad in ["", "Notes", "a/b", "a b", &"a".repeat(65)] {
            assert!(RootId::new(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn note_refs_round_trip_through_text_and_serde() {
        let note = NoteRef::parse("home:work/plan.md").unwrap();
        assert_eq!(note.to_string(), "home:work/plan.md");
        let json = serde_json::to_string(&note).unwrap();
        assert_eq!(serde_json::from_str::<NoteRef>(&json).unwrap(), note);
        assert!(serde_json::from_str::<NotePath>("\"../x\"").is_err());
    }
}
