//! A file arriving in parts: how a cloud agent's node takes a file of
//! any size from its hub, ahead of the message it belongs to.
//!
//! The parts are appended to a hidden file beside where the upload goes,
//! `<root>/<upload id>/.<name>.incoming`, and the file takes its name
//! once it is whole, so a file with an upload's name is always complete.
//!
//! ## Invariants
//!
//! - A part is taken only at the end of what is held, or at `0`, which
//!   starts the file over. Anything else changes nothing and answers
//!   with what is held, so a sender that lost an answer finds its place.
//! - What is held never passes the size the sender gave for the file.
//! - The upload's folder is checked as for every upload (`write`), and
//!   the incoming file must be a regular file: a symlink left there is
//!   refused, never written through.

use super::{write, UploadError, UploadStore, IO_TIMEOUT};
use aura_core_types::attachments::{AttachmentKind, AttachmentRef, UploadId};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// One part of a file being received.
#[derive(Debug, Clone, Copy)]
pub struct IncomingPart<'a> {
    /// Where in the file it starts; `0` starts the file over
    pub offset: u64,
    /// The whole file's size
    pub size: u64,
    /// Its bytes
    pub data: &'a [u8],
}

/// How much of a file is held after a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Received {
    /// The bytes held, from the file's start
    pub offset: u64,
    /// Whether the whole file is held, under its own name
    pub complete: bool,
}

impl UploadStore {
    /// Take `part` of the file `name` of upload `upload_id`. Returns what
    /// is held afterwards: the part's end when it was taken, else what
    /// was held already (a part out of order changes nothing).
    ///
    /// # Errors
    /// [`UploadError::BadName`] for a name that isn't plain, a part that
    /// would pass the file's size, or the write's error.
    pub async fn receive_part(
        &self,
        upload_id: &UploadId,
        name: &str,
        part: IncomingPart<'_>,
    ) -> Result<Received, UploadError> {
        let root = self.root.clone();
        // Only its upload and name place the file; the rest isn't known
        // until the message that carries it arrives.
        let place = AttachmentRef {
            upload_id: upload_id.clone(),
            name: name.to_string(),
            media_type: String::new(),
            kind: AttachmentKind::File,
            bytes: part.size,
            label: 0,
        };
        let (offset, size, data) = (part.offset, part.size, part.data.to_vec());
        write::blocking(&self.root, IO_TIMEOUT, move || {
            let folder = write::upload_folder(&root, &place)?;
            take(&folder, &place.name, offset, size, &data)
        })
        .await
    }

    /// Where `reference`'s file is once it was received whole, with the
    /// size the reference records; `None` when it isn't there, or not
    /// that size.
    #[must_use]
    pub fn received(&self, reference: &AttachmentRef) -> Option<PathBuf> {
        let path = self.local_path(reference)?;
        let meta = path.symlink_metadata().ok()?;
        (meta.file_type().is_file() && meta.len() == reference.bytes).then_some(path)
    }

    /// Remove every upload here that nothing was written to for `age`:
    /// files sent ahead of a message that never came for them. Returns
    /// how many uploads went. What can't be read or removed is left.
    pub async fn drop_stale(&self, age: Duration) -> usize {
        let root = self.root.clone();
        let work = move || Ok(stale_uploads(&root, age));
        write::blocking(&self.root, IO_TIMEOUT, work)
            .await
            .unwrap_or(0)
    }
}

/// Remove the folders right under `root` last written to over `age` ago;
/// how many went. A symlink there is never followed.
fn stale_uploads(root: &Path, age: Duration) -> usize {
    let Ok(entries) = fs::read_dir(root) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut dropped = 0;
    for entry in entries.flatten() {
        let folder = entry.path();
        let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        let stale = last_written(&folder)
            .and_then(|at| now.duration_since(at).ok())
            .is_some_and(|idle| idle > age);
        if is_folder && stale && fs::remove_dir_all(&folder).is_ok() {
            dropped += 1;
        }
    }
    dropped
}

/// When `folder` or a file right in it was last written.
fn last_written(folder: &Path) -> Option<SystemTime> {
    let own = folder.symlink_metadata().ok()?.modified().ok()?;
    let files = fs::read_dir(folder).ok()?.flatten();
    let newest = files
        .filter_map(|file| file.metadata().ok()?.modified().ok())
        .max();
    Some(newest.map_or(own, |newest| newest.max(own)))
}

/// The name a file has in its upload's folder while its parts arrive. It
/// starts with a dot, which no upload's name does.
fn incoming_name(name: &str) -> String {
    format!(".{name}.incoming")
}

/// Take the part `data` at `offset` of the `size`-byte file `name` in
/// `folder`.
fn take(
    folder: &Path,
    name: &str,
    offset: u64,
    size: u64,
    data: &[u8],
) -> Result<Received, UploadError> {
    let whole = folder.join(name);
    if regular_len(&whole)? == Some(size) {
        // Sent before, and whole: nothing more to take.
        return Ok(Received {
            offset: size,
            complete: true,
        });
    }
    let incoming = folder.join(incoming_name(name));
    let held = regular_len(&incoming)?.unwrap_or(0);
    if offset != 0 && offset != held {
        return Ok(Received {
            offset: held,
            complete: false,
        });
    }
    let end = offset
        .checked_add(data.len() as u64)
        .filter(|end| *end <= size)
        .ok_or_else(|| too_long(&incoming))?;
    append(&incoming, offset == 0, data)?;
    if end < size {
        return Ok(Received {
            offset: end,
            complete: false,
        });
    }
    // A rename replaces whatever is at the name, a symlink included.
    fs::rename(&incoming, &whole).map_err(|e| UploadError::io(&whole, e))?;
    Ok(Received {
        offset: end,
        complete: true,
    })
}

/// The size of the regular file at `path`, `None` when nothing is there.
/// Anything else there (a symlink, a folder) is refused.
fn regular_len(path: &Path) -> Result<Option<u64>, UploadError> {
    match path.symlink_metadata() {
        Ok(meta) if meta.file_type().is_file() => Ok(Some(meta.len())),
        Ok(_) => Err(UploadError::Escape {
            path: path.to_path_buf(),
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(UploadError::io(path, e)),
    }
}

/// Write `data` at the end of `path`, or as all of it when `from_start`.
fn append(path: &Path, from_start: bool, data: &[u8]) -> Result<(), UploadError> {
    let mut options = fs::OpenOptions::new();
    options.create(true);
    if from_start {
        options.write(true).truncate(true);
    } else {
        options.append(true);
    }
    let mut file = options.open(path).map_err(|e| UploadError::io(path, e))?;
    file.write_all(data)
        .and_then(|()| file.flush())
        .map_err(|e| UploadError::io(path, e))
}

fn too_long(path: &Path) -> UploadError {
    let error = std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        "the part passes the end of its file",
    );
    UploadError::io(path, error)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> UploadId {
        UploadId::parse("1-abcdef").unwrap()
    }

    fn part(offset: u64, size: u64, data: &[u8]) -> IncomingPart<'_> {
        IncomingPart { offset, size, data }
    }

    fn reference(name: &str, bytes: u64) -> AttachmentRef {
        AttachmentRef {
            upload_id: id(),
            name: name.to_string(),
            media_type: "application/octet-stream".to_string(),
            kind: AttachmentKind::File,
            bytes,
            label: 1,
        }
    }

    #[tokio::test]
    async fn parts_in_order_make_the_file_and_it_takes_its_name_only_when_whole() {
        let dir = tempfile::tempdir().unwrap();
        let store = UploadStore::new(dir.path());
        let got = store
            .receive_part(&id(), "a.bin", part(0, 10, b"0123"))
            .await;
        assert_eq!(
            got.unwrap(),
            Received {
                offset: 4,
                complete: false
            }
        );
        assert_eq!(store.received(&reference("a.bin", 10)), None);
        let got = store
            .receive_part(&id(), "a.bin", part(4, 10, b"456789"))
            .await;
        assert_eq!(
            got.unwrap(),
            Received {
                offset: 10,
                complete: true
            }
        );
        let path = store.received(&reference("a.bin", 10)).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"0123456789");
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
        // Another size is another file as far as a reference goes.
        assert_eq!(store.received(&reference("a.bin", 9)), None);
    }

    #[tokio::test]
    async fn a_part_out_of_order_changes_nothing_and_says_where_to_go_on() {
        let dir = tempfile::tempdir().unwrap();
        let store = UploadStore::new(dir.path());
        store
            .receive_part(&id(), "a.bin", part(0, 10, b"0123"))
            .await
            .unwrap();
        // Past what is held, and before it: neither is taken.
        for offset in [6, 2] {
            let got = store
                .receive_part(&id(), "a.bin", part(offset, 10, b"xx"))
                .await;
            assert_eq!(got.unwrap().offset, 4, "offset {offset}");
        }
        // A part sent again after its answer was lost: the sender sees
        // the node already holds it.
        store
            .receive_part(&id(), "a.bin", part(4, 10, b"45"))
            .await
            .unwrap();
        let again = store.receive_part(&id(), "a.bin", part(4, 10, b"45")).await;
        assert_eq!(again.unwrap().offset, 6);
        // Offset 0 starts over.
        let restart = store.receive_part(&id(), "a.bin", part(0, 10, b"ab")).await;
        assert_eq!(restart.unwrap().offset, 2);
        let rest = store
            .receive_part(&id(), "a.bin", part(2, 10, b"cdefghij"))
            .await;
        assert!(rest.unwrap().complete);
        let path = store.received(&reference("a.bin", 10)).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"abcdefghij");
        // Whole already: a sender that starts again is told so at once.
        let resent = store.receive_part(&id(), "a.bin", part(0, 10, b"zz")).await;
        assert_eq!(
            resent.unwrap(),
            Received {
                offset: 10,
                complete: true
            }
        );
    }

    #[tokio::test]
    async fn an_empty_file_a_long_part_and_a_bad_name_are_handled() {
        let dir = tempfile::tempdir().unwrap();
        let store = UploadStore::new(dir.path());
        let empty = store.receive_part(&id(), "empty", part(0, 0, b"")).await;
        assert!(empty.unwrap().complete);
        assert!(store.received(&reference("empty", 0)).is_some());

        let long = store
            .receive_part(&id(), "a.bin", part(0, 3, b"0123"))
            .await;
        assert!(long.unwrap_err().to_string().contains("passes the end"));
        assert_eq!(store.received(&reference("a.bin", 3)), None);

        for name in ["../a.bin", ".hidden", "a/b", ""] {
            let bad = store.receive_part(&id(), name, part(0, 1, b"x")).await;
            assert!(matches!(bad, Err(UploadError::BadName { .. })), "{name:?}");
        }
        assert!(!dir.path().parent().unwrap().join("a.bin").exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_symlink_where_the_parts_go_is_refused_not_written_through() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let victim = outside.path().join("victim");
        std::fs::write(&victim, b"keep").unwrap();
        let folder = dir.path().join("1-abcdef");
        std::fs::create_dir(&folder).unwrap();
        std::os::unix::fs::symlink(&victim, folder.join(".a.bin.incoming")).unwrap();
        let store = UploadStore::new(dir.path());
        let got = store
            .receive_part(&id(), "a.bin", part(0, 4, b"evil"))
            .await;
        assert!(matches!(got, Err(UploadError::Escape { .. })));
        assert_eq!(std::fs::read(&victim).unwrap(), b"keep");
    }

    #[tokio::test]
    async fn uploads_nothing_wrote_to_for_long_are_dropped_and_fresh_ones_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = UploadStore::new(dir.path());
        store
            .receive_part(&id(), "a.bin", part(0, 10, b"0123"))
            .await
            .unwrap();
        assert_eq!(store.drop_stale(Duration::from_secs(3600)).await, 0);
        assert!(dir.path().join("1-abcdef").is_dir());
        // With no age allowed, what is there is stale.
        assert_eq!(store.drop_stale(Duration::ZERO).await, 1);
        assert!(!dir.path().join("1-abcdef").exists());
        assert_eq!(store.drop_stale(Duration::ZERO).await, 0);
    }
}
