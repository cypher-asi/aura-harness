//! The bodies of aura-api's notes routes (`repos/aura-api/README.md`,
//! "Notes"), in its snake_case.

use serde::{Deserialize, Serialize};

/// A library: one synced folder of the signed-in user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Library {
    /// Its id, a UUID
    #[serde(rename = "library_id")]
    pub id: String,
    /// Its name, which matches a folder's
    pub name: String,
    /// When it was made, in ms since the epoch
    pub created_at_ms: i64,
}

/// One path's row in a library. A deletion is a tombstone: `deleted`,
/// no hash, size 0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// Where it is in the library
    pub path: String,
    /// Its content's SHA-256 (lowercase hex); `None` for a tombstone
    pub sha256: Option<String>,
    /// Its size in bytes
    pub size: u64,
    /// Its version, bumped by every commit to the path
    pub version: u32,
    /// Whether it is a tombstone
    pub deleted: bool,
    /// The commit number that last wrote it
    pub seq: u64,
    /// When it last changed, in ms since the epoch
    pub updated_at_ms: i64,
}

/// One page of a library's changes feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangesPage {
    /// Entries with `seq` above `since`, oldest first
    pub entries: Vec<FileEntry>,
    /// The last entry's seq, or `since` when the page is empty
    pub cursor: u64,
    /// Whether another page follows
    pub more: bool,
}

/// One change sent to commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitEntry {
    /// The path
    pub path: String,
    /// The last version this device agreed on, 0 when never seen
    pub base_version: u32,
    /// The content's SHA-256; `None` for a delete
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// Whether this deletes the path
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
}

/// What commit did with one entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CommitResult {
    /// Stored as `version` (0, with seq 0, for deleting a path that had
    /// no row)
    Ok {
        /// The path
        path: String,
        /// Its new version
        version: u32,
        /// Its new seq
        seq: u64,
    },
    /// The stored version wasn't the entry's `base_version`
    Conflict {
        /// The path
        path: String,
        /// What aura-api holds, if anything
        current: Option<FileEntry>,
    },
    /// The contents named aren't kept yet
    MissingObject {
        /// The path
        path: String,
    },
}

impl CommitResult {
    /// The path the result is about.
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            Self::Ok { path, .. } | Self::Conflict { path, .. } | Self::MissingObject { path } => {
                path
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bodies_read_and_write_aura_apis_snake_case() {
        let entry: FileEntry = serde_json::from_str(
            r#"{"path":"a.md","sha256":null,"size":0,"version":3,"deleted":true,"seq":9,"updated_at_ms":1700000000000}"#,
        )
        .unwrap();
        assert!(entry.deleted && entry.sha256.is_none());
        let library: Library = serde_json::from_str(
            r#"{"library_id":"0190f0f0-0000-7000-8000-000000000001","name":"Notes","created_at_ms":1}"#,
        )
        .unwrap();
        assert_eq!(library.id, "0190f0f0-0000-7000-8000-000000000001");
        let delete = CommitEntry {
            path: "a.md".into(),
            base_version: 3,
            sha256: None,
            deleted: true,
        };
        assert_eq!(
            serde_json::to_string(&delete).unwrap(),
            r#"{"path":"a.md","base_version":3,"deleted":true}"#
        );
        let results: Vec<CommitResult> = serde_json::from_str(
            r#"[{"path":"a","status":"ok","version":1,"seq":4},
                {"path":"b","status":"conflict","current":null},
                {"path":"c","status":"missing_object"}]"#,
        )
        .unwrap();
        assert_eq!(
            results.iter().map(CommitResult::path).collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
    }
}
