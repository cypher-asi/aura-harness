//! Renaming a channel: moving its slug, and the former slugs it keeps.
//!
//! A rename adds the `s/{new}` row and keeps `s/{old}`, both pointing at
//! the channel. What names a channel by its slug and can't follow a
//! rename (text that says `#old`, the folder of a channel without a
//! project, copies of the database) keeps reaching it, and no other
//! channel can take the old slug. A slug is free for a channel when no
//! `s/` row has it, or its row already points at that channel, so a
//! channel may take back a slug it had.

use super::keys::slug_key;
use super::{ChannelError, ChannelRecord, ChannelStore};
use crate::cf;
use rocksdb::WriteBatch;

impl ChannelStore {
    /// Give `record` the slug `slug`, staging its `s/` row into `batch`.
    /// The first rename sets [`ChannelRecord::created_slug`]. Renaming to
    /// the slug it has changes nothing.
    ///
    /// The caller holds the write lock until `batch` is committed, so the
    /// check and the write can't interleave with another rename or a
    /// create. `slug` was checked with `valid_slug` already.
    ///
    /// # Errors
    /// [`ChannelError::SlugTaken`] when another channel has or had
    /// `slug`; store, unsealing and decoding failures. `record` and
    /// `batch` are untouched on error.
    pub(super) fn stage_slug(
        &self,
        record: &mut ChannelRecord,
        slug: &str,
        batch: &mut WriteBatch,
    ) -> Result<(), ChannelError> {
        if record.slug == slug {
            return Ok(());
        }
        let what = format!("slug {slug}");
        if let Some(holder) = self.read::<String>(cf::CHANNELS, &slug_key(slug), &what)? {
            if holder != record.id {
                return Err(ChannelError::SlugTaken(slug.to_string()));
            }
        }
        let value = self.encode(&record.id, &what)?;
        let channels = self.cf(cf::CHANNELS)?;
        batch.put_cf(&channels, slug_key(slug), value);
        if record.created_slug.is_none() {
            record.created_slug = Some(record.slug.clone());
        }
        record.slug = slug.to_string();
        Ok(())
    }
}
