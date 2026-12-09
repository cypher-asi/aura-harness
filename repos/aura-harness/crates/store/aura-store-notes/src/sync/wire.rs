//! The bodies of textcat's cloud `/api/v1`, in its camelCase.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A cloud library: one synced folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    /// Its id, a lowercase UUID
    pub id: String,
    /// Its name, which matches a folder's
    pub name: String,
    /// When it was made (ISO 8601)
    pub created_at: String,
}

/// One path's row in a library. A deletion is a tombstone: `deleted`,
/// no hash, size 0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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
    /// The global sequence number of its last commit
    pub seq: u64,
    /// When it last changed (ISO 8601)
    pub updated_at: String,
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

/// An object as upload-urls is asked about it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ObjectRef {
    /// Its SHA-256
    pub sha256: String,
    /// Its size in bytes
    pub size: u64,
}

/// Where to PUT an object the cloud doesn't hold yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadTarget {
    /// The object's SHA-256
    pub sha256: String,
    /// The presigned URL, good for 10 minutes
    pub url: String,
    /// Always `PUT`
    pub method: String,
    /// Headers to send exactly as given
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
}

/// Where to GET an object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadTarget {
    /// The object's SHA-256
    pub sha256: String,
    /// The presigned URL, good for 10 minutes
    pub url: String,
}

/// One change sent to commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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
    /// Stored as `version`
    Ok {
        /// The path
        path: String,
        /// Its new version
        version: u32,
        /// Its new seq
        seq: u64,
    },
    /// The stored version wasn't the entry's `baseVersion`
    Conflict {
        /// The path
        path: String,
        /// What the cloud holds, if anything
        current: Option<FileEntry>,
    },
    /// The object was never announced, or isn't stored at its size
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
    fn bodies_read_and_write_textcats_camel_case() {
        let entry: FileEntry = serde_json::from_str(
            r#"{"path":"a.md","sha256":null,"size":0,"version":3,"deleted":true,"seq":9,"updatedAt":"2026-01-01T00:00:00Z"}"#,
        )
        .unwrap();
        assert!(entry.deleted && entry.sha256.is_none());
        let delete = CommitEntry {
            path: "a.md".into(),
            base_version: 3,
            sha256: None,
            deleted: true,
        };
        assert_eq!(
            serde_json::to_string(&delete).unwrap(),
            r#"{"path":"a.md","baseVersion":3,"deleted":true}"#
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
