//! [`Tree`]: a domain of the files under one folder whose paths match
//! its rules (`sessions/<agent>/<ms>.json`...), each a row keyed by its
//! path under the data dir, its bytes as they are. Stamped by size and
//! modification time, so a pass reads only the files that changed.

use super::files::{read, MAX_FILE};
use super::{Domain, LocalRow, Stamped};
use aura_db::Table;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// A path shape under the tree's root, by segment: `*` is any name,
/// `*.json` any name with that ending, anything else itself.
pub type TreeRule = (&'static [&'static str], Table);

/// One store made of the files of a folder that match its rules.
#[derive(Debug)]
pub struct TreeGroup {
    /// Its name in verify's report and the logs
    pub name: &'static str,
    /// The folder, under the data dir
    pub root: &'static str,
    pub rules: &'static [TreeRule],
    /// The tables of `rules`, without repeats, in their order
    pub tables: &'static [Table],
}

/// The sessions (each agent's conversation, rewritten every turn) and the
/// chat notes, under `sessions/`.
pub const SESSIONS: TreeGroup = TreeGroup {
    name: "sessions",
    root: "sessions",
    rules: &[
        (&["*", "*.json"], Table::Sessions),
        (&["*", "notes.jsonl"], Table::ChatNotes),
    ],
    tables: &[Table::Sessions, Table::ChatNotes],
};

/// Every tree group in the data dir, in section 7.1's order.
pub const TREE_GROUPS: &[&TreeGroup] = &[&SESSIONS];

/// The files of one folder that match a group's rules, as one domain.
pub struct Tree {
    /// The data dir
    base: PathBuf,
    group: &'static TreeGroup,
}

impl Tree {
    /// The files of `group` under the data dir `base`.
    #[must_use]
    pub const fn new(base: PathBuf, group: &'static TreeGroup) -> Self {
        Self { base, group }
    }

    /// Every matching file, by its path under the data dir, its table and
    /// its metadata.
    fn files(&self) -> Result<Vec<(String, Table, std::fs::Metadata)>, String> {
        let mut found = Vec::new();
        let depth = self.group.rules.iter().map(|(shape, _)| shape.len()).max();
        walk(
            &self.base.join(self.group.root),
            &mut Vec::new(),
            depth.unwrap_or(0),
            &mut |segments, meta| {
                if let Some(table) = self.table_of(segments) {
                    let mut key = self.group.root.to_string();
                    for segment in segments {
                        key.push('/');
                        key.push_str(segment);
                    }
                    found.push((key, table, meta));
                }
            },
        )?;
        Ok(found)
    }

    fn table_of(&self, segments: &[String]) -> Option<Table> {
        self.group
            .rules
            .iter()
            .find(|(shape, _)| matches(shape, segments))
            .map(|&(_, table)| table)
    }
}

/// Whether `segments` has `shape`.
fn matches(shape: &[&str], segments: &[String]) -> bool {
    shape.len() == segments.len()
        && shape
            .iter()
            .zip(segments)
            .all(|(want, got)| match want.strip_prefix('*') {
                Some("") => true,
                Some(ending) => got.len() > ending.len() && got.ends_with(ending),
                None => want == got,
            })
}

/// Call `found` with each file under `dir` down to `depth` segments,
/// by its segments under the root. Names that aren't UTF-8 are skipped.
fn walk(
    dir: &Path,
    segments: &mut Vec<String>,
    depth: usize,
    found: &mut dyn FnMut(&[String], std::fs::Metadata),
) -> Result<(), String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(format!("listing {}: {err}", dir.display())),
    };
    for entry in entries {
        let entry = entry.map_err(|e| format!("listing {}: {e}", dir.display()))?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        segments.push(name);
        if meta.is_dir() && segments.len() < depth {
            walk(&entry.path(), segments, depth, found)?;
        } else if meta.is_file() {
            found(segments, meta);
        }
        segments.pop();
    }
    Ok(())
}

/// A file's stamp: its size and modification time.
fn stamp(meta: &std::fs::Metadata) -> Vec<u8> {
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    let mut out = meta.len().to_be_bytes().to_vec();
    out.extend_from_slice(&modified.to_be_bytes());
    out
}

impl Domain for Tree {
    fn name(&self) -> &'static str {
        self.group.name
    }

    fn tables(&self) -> &'static [Table] {
        self.group.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let mut rows = Vec::new();
        for (key, table, _) in self.files()? {
            if let Some(plain) = read(&self.base.join(&key))? {
                rows.push(LocalRow {
                    table,
                    key: key.into_bytes(),
                    plain,
                });
            }
        }
        Ok(rows)
    }

    fn stamps(&self) -> Option<Result<Vec<Stamped>, String>> {
        Some(self.files().map(|files| {
            files
                .into_iter()
                .filter(|(_, _, meta)| meta.len() <= MAX_FILE)
                .map(|(key, table, meta)| Stamped {
                    table,
                    key: key.into_bytes(),
                    stamp: stamp(&meta),
                })
                .collect()
        }))
    }

    fn read(&self, _table: Table, key: &[u8]) -> Result<Option<Vec<u8>>, String> {
        let key = std::str::from_utf8(key).map_err(|e| format!("a key that isn't a path: {e}"))?;
        if !key.starts_with(self.group.root) || key.split('/').any(|s| s == ".." || s.is_empty()) {
            return Err(format!(
                "{key} isn't a path of the {} store",
                self.group.name
            ));
        }
        read(&self.base.join(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_match_by_segment_and_ending() {
        let path = |p: &str| p.split('/').map(str::to_string).collect::<Vec<_>>();
        assert!(matches(&["*", "*.json"], &path("ab/12.json")));
        assert!(!matches(&["*", "*.json"], &path("ab/.json")));
        assert!(!matches(&["*", "*.json"], &path("ab/12.json.tmp")));
        assert!(matches(&["*", "notes.jsonl"], &path("ab/notes.jsonl")));
        assert!(!matches(&["*", "*.json"], &path("ab/cd/12.json")));
    }

    #[test]
    fn matching_files_are_rows_and_others_are_not() {
        let dir = tempfile::tempdir().unwrap();
        let agent = dir.path().join("sessions").join("ab");
        std::fs::create_dir_all(agent.join("deeper")).unwrap();
        std::fs::write(agent.join("12.json"), b"{}").unwrap();
        std::fs::write(agent.join("notes.jsonl"), b"{}\n").unwrap();
        std::fs::write(agent.join("12.json.tmp"), b"half").unwrap();
        std::fs::write(agent.join("deeper").join("1.json"), b"{}").unwrap();
        let tree = Tree::new(dir.path().to_path_buf(), &SESSIONS);
        let mut keys: Vec<(Table, String)> = tree
            .rows()
            .unwrap()
            .into_iter()
            .map(|row| (row.table, String::from_utf8(row.key).unwrap()))
            .collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                (Table::Sessions, "sessions/ab/12.json".to_string()),
                (Table::ChatNotes, "sessions/ab/notes.jsonl".to_string()),
            ]
        );
        assert_eq!(tree.stamps().unwrap().unwrap().len(), 2);
    }

    #[test]
    fn a_read_outside_the_store_is_refused() {
        let tree = Tree::new(PathBuf::from("/data"), &SESSIONS);
        for key in [
            "../etc/passwd",
            "sessions/../x",
            "other/a.json",
            "sessions//a",
        ] {
            assert!(tree.read(Table::Sessions, key.as_bytes()).is_err(), "{key}");
        }
    }
}
