//! People, topics, agents and files a note's mentions name. An entity is
//! keyed by its kind and its canonical label; its fields (what the user
//! types into Details) are the only part not rebuilt from the notes.

use crate::mentions::Sigil;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// What an entity is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    /// `@name`, not an agent
    Person,
    /// `@name` of an agent (`@sidekick`, `@claude`, any Aura agent)
    Agent,
    /// `#topic`
    Topic,
    /// `[[file]]`
    File,
}

impl EntityKind {
    /// The kind a mention with `sigil` names; `is_agent` says whether an
    /// `@` label is an agent's.
    #[must_use]
    pub const fn of(sigil: Sigil, is_agent: bool) -> Self {
        match sigil {
            Sigil::Hash => Self::Topic,
            Sigil::Link => Self::File,
            Sigil::At if is_agent => Self::Agent,
            Sigil::At => Self::Person,
        }
    }

    /// Its name in keys and the UI.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Agent => "agent",
            Self::Topic => "topic",
            Self::File => "file",
        }
    }

    /// The kind named `name`.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Person, Self::Agent, Self::Topic, Self::File]
            .into_iter()
            .find(|kind| kind.as_str() == name)
    }
}

/// An entity's identity.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EntityKey {
    /// What it is
    pub kind: EntityKind,
    /// Its label folded ([`canonical_label`])
    pub canonical: String,
}

impl EntityKey {
    /// The key of `label` of `kind`, folding the label.
    #[must_use]
    pub fn new(kind: EntityKind, label: &str) -> Self {
        let canonical = match kind {
            EntityKind::File => canonical_link(label),
            _ => canonical_label(label),
        };
        Self { kind, canonical }
    }
}

impl fmt::Display for EntityKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.kind.as_str(), self.canonical)
    }
}

/// What the user wrote about an entity in Details: the one part of the
/// entity index that is kept, not rebuilt from the notes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityRecord {
    /// Whose it is
    pub key: EntityKey,
    /// The label as last shown
    pub label: String,
    /// Other labels that name it
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Its fields, by name
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
    /// When it last changed, in ms since the epoch
    pub updated_ms: u64,
}

/// `label` folded for matching: trimmed, runs of whitespace made one
/// space, lowercased.
#[must_use]
pub fn canonical_label(label: &str) -> String {
    label
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// A `[[link]]` target folded: as [`canonical_label`], without a `.md`
/// extension, so `[[Plan]]` and `[[plan.md]]` name the same file.
#[must_use]
pub fn canonical_link(target: &str) -> String {
    let folded = canonical_label(target);
    match folded.strip_suffix(".md") {
        Some(stem) if !stem.is_empty() => stem.to_owned(),
        _ => folded,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_fold_whitespace_and_case() {
        assert_eq!(canonical_label("  Road   Map\t2027 "), "road map 2027");
        assert_eq!(canonical_label("ÄRGER"), "ärger");
        assert_eq!(canonical_link("Notes/Plan.md"), "notes/plan");
        assert_eq!(canonical_link(".md"), ".md");
    }

    #[test]
    fn kinds_follow_the_sigil() {
        assert_eq!(EntityKind::of(Sigil::At, true), EntityKind::Agent);
        assert_eq!(EntityKind::of(Sigil::At, false), EntityKind::Person);
        assert_eq!(EntityKind::of(Sigil::Hash, false), EntityKind::Topic);
        assert_eq!(EntityKind::of(Sigil::Link, true), EntityKind::File);
        for kind in [EntityKind::Person, EntityKind::File] {
            assert_eq!(EntityKind::parse(kind.as_str()), Some(kind));
        }
    }

    #[test]
    fn records_round_trip_through_serde() {
        let record = EntityRecord {
            key: EntityKey::new(EntityKind::Person, "Ana Lopez"),
            label: "Ana Lopez".into(),
            aliases: vec!["ana".into()],
            fields: BTreeMap::from([("role".into(), "design".into())]),
            updated_ms: 7,
        };
        let json = serde_json::to_string(&record).unwrap();
        assert_eq!(serde_json::from_str::<EntityRecord>(&json).unwrap(), record);
        assert_eq!(record.key.to_string(), "person/ana lopez");
    }
}
