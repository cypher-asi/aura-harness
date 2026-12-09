//! `note_chat_archive`: textcat's chats, imported as transcripts.

use super::codec::{Family, Result};
use super::{ArchivedChat, NotesDbError};
use crate::cf;
use aura_core_notes::NoteRef;
use rocksdb::WriteBatch;

/// The imported chats.
#[derive(Clone)]
pub struct NoteChatArchive {
    family: Family,
}

impl std::fmt::Debug for NoteChatArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NoteChatArchive")
            .field("sealed", &self.family.is_sealed())
            .finish_non_exhaustive()
    }
}

fn note_prefix(note: &NoteRef) -> Vec<u8> {
    format!("c/{note}\0").into_bytes()
}

fn chat_key(note: &NoteRef, id: &str) -> Vec<u8> {
    let mut key = note_prefix(note);
    key.extend_from_slice(id.as_bytes());
    key
}

fn id_key(id: &str) -> Vec<u8> {
    format!("i/{id}").into_bytes()
}

fn checked(id: &str) -> Result<&str> {
    if ArchivedChat::valid_id(id) {
        Ok(id)
    } else {
        Err(NotesDbError::InvalidChatId(id.to_owned()))
    }
}

impl NoteChatArchive {
    /// The imported chats of `store`, sealed when it is.
    #[must_use]
    pub fn for_store(store: &crate::RocksStore) -> Self {
        Self {
            family: Family::of(store, cf::NOTE_CHAT_ARCHIVE),
        }
    }

    /// Store each of `chats` whose id has no row yet, in one batch, so an
    /// import run twice stores each chat once. Returns how many were
    /// stored.
    ///
    /// # Errors
    /// [`NotesDbError::InvalidChatId`], sealing, encoding and store
    /// failures; nothing is stored then.
    pub fn import(&self, chats: &[ArchivedChat]) -> Result<usize> {
        let _guard = self.family.lock();
        let mut batch = WriteBatch::default();
        let mut stored = 0;
        let mut seen = std::collections::HashSet::new();
        for chat in chats {
            let id = checked(&chat.id)?;
            if !seen.insert(id) || self.family.get_raw(&id_key(id))?.is_some() {
                continue;
            }
            self.stage(&mut batch, chat)?;
            stored += 1;
        }
        self.family.commit(batch)?;
        Ok(stored)
    }

    fn stage(&self, batch: &mut WriteBatch, chat: &ArchivedChat) -> Result<()> {
        let key = chat_key(&chat.note, &chat.id);
        self.family.put(batch, &key, chat)?;
        self.family.put_raw(batch, &id_key(&chat.id), &key)
    }

    /// The chats of `note`, by id.
    ///
    /// # Errors
    /// Unsealing, decoding and store failures.
    pub fn for_note(&self, note: &NoteRef) -> Result<Vec<ArchivedChat>> {
        Ok(self
            .family
            .scan::<ArchivedChat>(&note_prefix(note))?
            .into_iter()
            .map(|(_, chat)| chat)
            .collect())
    }

    /// The chat `id`.
    ///
    /// # Errors
    /// Unsealing, decoding and store failures.
    pub fn get(&self, id: &str) -> Result<Option<ArchivedChat>> {
        let Some(key) = self.family.get_raw(&id_key(checked(id)?))? else {
            return Ok(None);
        };
        self.family.get(&key)
    }

    /// `from` is now `to` (renamed or moved; a folder moves every note in
    /// it): its chats follow, in one batch. Returns how many moved.
    ///
    /// # Errors
    /// Unsealing, encoding and store failures; nothing moves then.
    pub fn move_note(&self, from: &NoteRef, to: &NoteRef) -> Result<usize> {
        let _guard = self.family.lock();
        let all = self.family.scan::<ArchivedChat>(b"c/")?;
        let mut batch = WriteBatch::default();
        let mut moved = 0;
        for (key, mut chat) in all {
            if chat.note.root != from.root || !chat.note.path.starts_with(&from.path) {
                continue;
            }
            let rest = &chat.note.path.as_str()[from.path.as_str().len()..];
            let Ok(path) = aura_core_notes::NotePath::new(&format!("{}{rest}", to.path)) else {
                continue;
            };
            chat.note = NoteRef::new(to.root.clone(), path);
            self.family.delete(&mut batch, &key)?;
            self.stage(&mut batch, &chat)?;
            moved += 1;
        }
        self.family.commit(batch)?;
        Ok(moved)
    }
}
