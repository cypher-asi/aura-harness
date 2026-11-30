//! [`Files`]: a domain of files under one folder, each a row keyed by its
//! path there, its bytes as they are (`docs/postgres-migration.md`
//! section 1.2's JSON stores: process history, approval rules, the
//! inbox's saved state...). Plaintext files are sealed on the way in, as
//! every row is.

use super::{Domain, LocalRow};
use aura_db::Table;
use std::io::ErrorKind;
use std::path::PathBuf;

/// Largest file copied: anything larger stays a file only (D8).
pub const MAX_FILE: u64 = 50 * 1024 * 1024;

/// Which file, relative to the folder, goes in which table.
pub type FileTable = (&'static str, Table);

/// One store made of files in one folder.
#[derive(Debug)]
pub struct FileGroup {
    /// Its name in verify's report and the logs
    pub name: &'static str,
    pub files: &'static [FileTable],
    /// The tables of `files`, without repeats, in their order
    pub tables: &'static [Table],
}

/// The hub's process history and approval rules, in the data dir.
pub const HUB_FILES: FileGroup = FileGroup {
    name: "hub files",
    files: &[
        ("process_history.json", Table::ProcessHistory),
        ("approvals.json", Table::ApprovalRules),
    ],
    tables: &[Table::ProcessHistory, Table::ApprovalRules],
};

/// The inbox's saved state: owed reports and queued inbox work, written
/// every 200 ms while it changes; each pass copies the latest.
pub const OWED_REPORTS: FileGroup = FileGroup {
    name: "owed reports",
    files: &[("inbox-owed.json", Table::OwedReports)],
    tables: &[Table::OwedReports],
};

/// The integrations: their settings, and their keys, which the local
/// file holds sealed already and the copy seals again.
pub const INTEGRATIONS: FileGroup = FileGroup {
    name: "integrations",
    files: &[
        ("integrations/config.json", Table::Integrations),
        ("integrations/secrets.sealed", Table::IntegrationSecrets),
    ],
    tables: &[Table::Integrations, Table::IntegrationSecrets],
};

/// Every group in the data dir, in section 7.1's order.
pub const DATA_DIR_GROUPS: &[&FileGroup] = &[&HUB_FILES, &OWED_REPORTS, &INTEGRATIONS];

/// Files of one folder, as one domain.
pub struct Files {
    dir: PathBuf,
    group: &'static FileGroup,
}

impl Files {
    /// The files of `group` in `dir`.
    #[must_use]
    pub const fn new(dir: PathBuf, group: &'static FileGroup) -> Self {
        Self { dir, group }
    }
}

impl Domain for Files {
    fn name(&self) -> &'static str {
        self.group.name
    }

    fn tables(&self) -> &'static [Table] {
        self.group.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let mut rows = Vec::new();
        for &(file, table) in self.group.files {
            if let Some(plain) = read(&self.dir.join(file))? {
                rows.push(LocalRow {
                    table,
                    key: file.as_bytes().to_vec(),
                    plain,
                });
            }
        }
        Ok(rows)
    }
}

/// The bytes of `path`, `None` when there is no such file or it is
/// larger than [`MAX_FILE`] (which stays a file only, and says so).
///
/// # Errors
/// It can't be read.
pub(crate) fn read(path: &std::path::Path) -> Result<Option<Vec<u8>>, String> {
    let size = match std::fs::metadata(path) {
        Ok(meta) => meta.len(),
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("reading {}: {err}", path.display())),
    };
    if size > MAX_FILE {
        tracing::warn!(path = %path.display(), size, "too large for the Postgres copy; kept local only");
        return Ok(None);
    }
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        // Gone between the two calls: as if it never was.
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("reading {}: {err}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn present_files_are_rows_keyed_by_path_and_missing_ones_are_not() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("approvals.json"), b"{\"rules\":[]}").unwrap();
        let rows = Files::new(dir.path().to_path_buf(), &HUB_FILES)
            .rows()
            .unwrap();
        assert_eq!(
            rows,
            [LocalRow {
                table: Table::ApprovalRules,
                key: b"approvals.json".to_vec(),
                plain: b"{\"rules\":[]}".to_vec(),
            }]
        );
    }

    #[test]
    fn each_groups_tables_are_its_files_tables() {
        for group in DATA_DIR_GROUPS {
            let mut listed = Vec::new();
            for &(_, table) in group.files {
                if !listed.contains(&table) {
                    listed.push(table);
                }
            }
            assert_eq!(listed, group.tables, "{}", group.name);
            let names: HashSet<&str> = group.files.iter().map(|&(file, _)| file).collect();
            assert_eq!(names.len(), group.files.len(), "{}", group.name);
        }
    }
}
