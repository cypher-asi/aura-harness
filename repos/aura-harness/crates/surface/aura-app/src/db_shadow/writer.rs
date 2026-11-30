//! The writer id this data dir's sync takes Postgres leases with, kept in
//! `<data dir>/.aura-db-writer` so a restarted app takes back its own
//! leases at once instead of waiting for them to lapse. Only one process
//! opens a data dir's store, so only one uses its id at a time.

use aura_db::Uuid;
use std::io::ErrorKind;
use std::path::Path;

/// The file the writer id is kept in, under the data dir.
const WRITER_FILENAME: &str = ".aura-db-writer";

/// The data dir's writer id, made (a UUIDv7) the first time.
///
/// # Errors
/// The file can't be read or written, or doesn't hold an id.
pub(super) async fn writer_id(data_dir: &Path) -> Result<Uuid, String> {
    let path = data_dir.join(WRITER_FILENAME);
    match tokio::fs::read_to_string(&path).await {
        Ok(text) => Uuid::parse_str(text.trim())
            .map_err(|e| format!("{} doesn't hold a writer id: {e}", path.display())),
        Err(err) if err.kind() == ErrorKind::NotFound => {
            let id = Uuid::now_v7();
            // Written whole, then renamed, so a crash leaves no half id.
            let fresh = data_dir.join(format!("{WRITER_FILENAME}.new"));
            tokio::fs::write(&fresh, format!("{id}\n"))
                .await
                .map_err(|e| format!("writing {}: {e}", fresh.display()))?;
            tokio::fs::rename(&fresh, &path)
                .await
                .map_err(|e| format!("saving {}: {e}", path.display()))?;
            Ok(id)
        }
        Err(err) => Err(format!("reading {}: {err}", path.display())),
    }
}

/// The data dir's writer id when it has one; creates nothing.
///
/// # Errors
/// The file can't be read, or doesn't hold an id.
pub(crate) async fn existing_writer_id(data_dir: &Path) -> Result<Option<Uuid>, String> {
    let path = data_dir.join(WRITER_FILENAME);
    match tokio::fs::read_to_string(&path).await {
        Ok(text) => Uuid::parse_str(text.trim())
            .map(Some)
            .map_err(|e| format!("{} doesn't hold a writer id: {e}", path.display())),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("reading {}: {err}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_existing_id_is_read_and_a_missing_one_is_not_made() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(existing_writer_id(dir.path()).await.unwrap(), None);
        assert!(!dir.path().join(WRITER_FILENAME).exists());
        let made = writer_id(dir.path()).await.unwrap();
        assert_eq!(existing_writer_id(dir.path()).await.unwrap(), Some(made));
    }

    #[tokio::test]
    async fn the_id_is_made_once_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let first = writer_id(dir.path()).await.unwrap();
        assert_eq!(writer_id(dir.path()).await.unwrap(), first);
        let saved = std::fs::read_to_string(dir.path().join(WRITER_FILENAME)).unwrap();
        assert_eq!(saved.trim(), first.to_string());
    }

    #[tokio::test]
    async fn a_file_that_isnt_an_id_is_refused_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(WRITER_FILENAME);
        std::fs::write(&path, "not an id").unwrap();
        let err = writer_id(dir.path()).await.unwrap_err();
        assert!(err.contains(".aura-db-writer"), "{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "not an id");
    }
}
