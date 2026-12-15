//! Where an entry is in a tree ([`super`]), kept on the entry
//! ([`crate::MergeEntry::place`]) so a view can draw the tree: the
//! entry's `detail` says the same in a sentence, which nothing should
//! have to parse.
//!
//! ## Invariants
//!
//! - A place is a record of the forest, never read back by the queue:
//!   losing or mistaking one changes what a view draws, never what runs
//!   or lands.
//! - Only an entry a tree holds has one. It goes when the entry starts a
//!   run, finishes, or is put back by anything but its tree.

use serde::{Deserialize, Serialize};

/// What an entry does, or waits for, in a tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceAt {
    /// Given to a leaf, or waiting for one with room; not checked yet
    Waiting,
    /// In the chain its leaf checks now
    Checking,
    /// In a chain of its leaf that failed, narrowed down by halves
    Narrowing,
    /// Passed its leaf's check; waits for the root
    Passed,
    /// In the root's check, which lands it
    Root,
    /// Runs on its own, or does next
    Alone,
    /// Written by a newer queue
    #[serde(other)]
    Unknown,
}

/// Where an entry is in a tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TreePlace {
    /// Its leaf, from 0; `None` when no leaf holds it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf: Option<usize>,
    /// What it does there
    pub at: PlaceAt,
}

impl TreePlace {
    /// On leaf `leaf`, at `at`.
    #[must_use]
    pub const fn on(leaf: usize, at: PlaceAt) -> Self {
        Self {
            leaf: Some(leaf),
            at,
        }
    }

    /// On no leaf, at `at`.
    #[must_use]
    pub const fn off(at: PlaceAt) -> Self {
        Self { leaf: None, at }
    }
}

/// Read an entry's place, taking one that doesn't read (a newer
/// queue's) as none: a place is only drawn, so it must never cost the
/// entry, or the queue file holding it, its reading.
///
/// # Errors
/// The value is no JSON value at all.
pub fn lenient<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<TreePlace>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| match serde_json::from_value(value) {
        Ok(place) => Some(place),
        Err(error) => {
            tracing::debug!(%error, "Dropped an entry's place in the tree: it doesn't read");
            None
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_reads_back_and_one_of_a_newer_queue_reads_as_unknown() {
        let place = TreePlace::on(2, PlaceAt::Passed);
        let text = serde_json::to_string(&place).unwrap_or_default();
        assert_eq!(text, r#"{"leaf":2,"at":"passed"}"#);
        assert_eq!(serde_json::from_str::<TreePlace>(&text).ok(), Some(place));
        let alone = serde_json::to_string(&TreePlace::off(PlaceAt::Alone)).unwrap_or_default();
        assert_eq!(alone, r#"{"at":"alone"}"#);
        let newer: Option<TreePlace> = serde_json::from_str(r#"{"leaf":1,"at":"middle"}"#).ok();
        assert_eq!(newer, Some(TreePlace::on(1, PlaceAt::Unknown)));
    }
}
