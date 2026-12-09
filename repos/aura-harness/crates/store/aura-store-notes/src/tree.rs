//! The list's folder trees, read lazily one folder at a time, the walk
//! the index and Recent use, and search through note contents.

use crate::atomic::is_temp_name;
use crate::error::{io, Result};
use crate::files::modified_ms;
use crate::roots::{Root, Roots};
use aura_core_notes::search::{find_lines, LineHit};
use aura_core_notes::{FileKind, NotePath, NoteRef};
use serde::{Deserialize, Serialize};

/// Most files a walk of one root reads; a bigger root is cut there and
/// says so in the log.
pub const WALK_LIMIT: usize = 50_000;

/// A file or folder in a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeEntry {
    /// Where it is in its root
    pub path: NotePath,
    /// Whether it is a folder
    pub folder: bool,
    /// For a file, its kind by name (binary is only known once opened)
    pub kind: Option<FileKind>,
    /// When it last changed, in ms since the epoch
    pub modified_ms: u64,
    /// Its size, for a file
    pub byte_len: u64,
}

/// What is in `folder` of `root` (its top when `None`): folders first,
/// then files, each by name ignoring case. Hidden entries (a leading `.`)
/// and temp files are left out, and so are symlinks that lead out of the
/// root.
///
/// # Errors
/// A path leaving its root, IO failures.
pub fn list(root: &Root, folder: Option<&NotePath>) -> Result<Vec<TreeEntry>> {
    let dir = match folder {
        Some(folder) => root.resolve(folder)?,
        None => root.dir.clone(),
    };
    let reader = std::fs::read_dir(&dir).map_err(io("listing", &dir))?;
    let mut entries: Vec<TreeEntry> = reader
        .filter_map(std::result::Result::ok)
        .filter_map(|entry| entry_of(root, folder, &entry))
        .collect();
    entries.sort_by(|a, b| {
        b.folder.cmp(&a.folder).then_with(|| {
            a.path
                .file_name()
                .to_lowercase()
                .cmp(&b.path.file_name().to_lowercase())
        })
    });
    Ok(entries)
}

fn entry_of(
    root: &Root,
    folder: Option<&NotePath>,
    entry: &std::fs::DirEntry,
) -> Option<TreeEntry> {
    let name = entry.file_name().into_string().ok()?;
    if name.starts_with('.') || is_temp_name(&name) {
        return None;
    }
    let path = match folder {
        Some(folder) => folder.join(&name).ok()?,
        None => NotePath::top(&name).ok()?,
    };
    // `metadata` follows symlinks; `resolve` refuses one leading out.
    root.resolve(&path).ok()?;
    let info = std::fs::metadata(entry.path()).ok()?;
    let folder = info.is_dir();
    Some(TreeEntry {
        kind: (!folder).then(|| FileKind::detect(&path, b"")),
        modified_ms: modified_ms(&info),
        byte_len: if folder { 0 } else { info.len() },
        folder,
        path,
    })
}

/// Every file in `root`, depth first, up to [`WALK_LIMIT`]. Folders that
/// can't be read are passed over.
#[must_use]
pub fn walk(root: &Root) -> Vec<TreeEntry> {
    let mut files = Vec::new();
    let mut folders: Vec<Option<NotePath>> = vec![None];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = list(root, folder.as_ref()) else {
            tracing::debug!(root = %root.id, "a folder of a notes root couldn't be listed");
            continue;
        };
        for entry in entries {
            if entry.folder {
                folders.push(Some(entry.path));
            } else if files.len() < WALK_LIMIT {
                files.push(entry);
            } else {
                tracing::warn!(root = %root.id, limit = WALK_LIMIT, "notes root walk cut short");
                return files;
            }
        }
    }
    files
}

/// The `n` most recently changed text files across `roots`, newest first.
#[must_use]
pub fn recent(roots: &Roots, n: usize) -> Vec<(NoteRef, TreeEntry)> {
    let mut all: Vec<(NoteRef, TreeEntry)> = roots
        .all()
        .iter()
        .flat_map(|root| {
            walk(root)
                .into_iter()
                .filter(|entry| entry.kind.is_some_and(FileKind::is_text))
                .map(|entry| (NoteRef::new(root.id.clone(), entry.path.clone()), entry))
        })
        .collect();
    all.sort_by_key(|(_, entry)| std::cmp::Reverse(entry.modified_ms));
    all.truncate(n);
    all
}

/// A note holding a searched text, and where.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentHit {
    /// The note
    pub note: NoteRef,
    /// Its lines holding the text
    pub lines: Vec<LineHit>,
}

/// Lines per note a content search returns.
pub const LINES_PER_NOTE: usize = 3;

/// Notes across `roots` whose text holds `query` (ignoring case), at most
/// `limit` of them. Only Markdown and plain text files are read, each up
/// to 1 MiB.
#[must_use]
pub fn search_contents(roots: &Roots, query: &str, limit: usize) -> Vec<ContentHit> {
    let mut hits = Vec::new();
    for root in roots.all() {
        for entry in walk(root) {
            if hits.len() >= limit {
                return hits;
            }
            let readable = matches!(entry.kind, Some(FileKind::Markdown | FileKind::PlainText));
            if !readable || entry.byte_len > 1024 * 1024 {
                continue;
            }
            let Ok(file) = root.resolve(&entry.path) else {
                continue;
            };
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            let lines = find_lines(&text, query, LINES_PER_NOTE);
            if !lines.is_empty() {
                hits.push(ContentHit {
                    note: NoteRef::new(root.id.clone(), entry.path),
                    lines,
                });
            }
        }
    }
    hits
}
