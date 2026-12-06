//! Renaming a channel from its edit form: the checks of the new slug,
//! why one is refused, and the log line of a rename.
//!
//! The store keeps every slug a channel had leading to it
//! (`aura_store_db::channels`), so what can't follow a rename keeps
//! working: text naming `#old` (posts, histories, memories, plans, boot
//! records) and the folder of a channel without a project, named after
//! the slug it was made with ([`ChannelRecord::slug_at_creation`]).
//! Everything else the app keys by the channel id, and what it shows
//! (prompts, INFO, the channels list) reads the slug fresh each time.

use super::*;
use aura_store_db::ChannelError;

/// Why the session refused the slug of a channel edit; nothing of the
/// edit changed. The UI shows `reason` under the edit form's slug.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub(crate) struct SlugRefused {
    /// The slug refused
    pub(crate) slug: String,
    /// Why, as a sentence
    pub(crate) reason: String,
}

impl SlugRefused {
    /// `slug` is not 1-40 characters of a-z, 0-9 and -.
    fn invalid(slug: &str) -> Self {
        Self {
            slug: slug.to_string(),
            reason: format!("`{slug}` is not a valid slug: use 1-40 characters of a-z, 0-9 and -"),
        }
    }
}

/// The slug an edit asks for, trimmed: `None` when blank (the channel
/// keeps its slug).
///
/// # Errors
/// [`SlugRefused`] for a malformed slug.
pub(super) fn checked_slug(slug: &str) -> Result<Option<String>, SlugRefused> {
    let slug = slug.trim();
    if slug.is_empty() {
        return Ok(None);
    }
    if !valid_slug(slug) {
        return Err(SlugRefused::invalid(slug));
    }
    Ok(Some(slug.to_string()))
}

/// `error` as a [`SlugRefused`] when the store refused the slug, naming
/// who holds it; any other error as it is.
pub(super) fn refused(store: &ChannelStore, error: anyhow::Error) -> anyhow::Error {
    match error.downcast_ref::<ChannelError>() {
        Some(ChannelError::InvalidSlug(slug)) => SlugRefused::invalid(slug).into(),
        Some(ChannelError::SlugTaken(slug)) => SlugRefused {
            slug: slug.clone(),
            reason: holder_reason(store, slug),
        }
        .into(),
        _ => error,
    }
}

/// Why `slug` can't be taken: the channel it leads to has it, had it
/// before a rename, or is archived. Reads the store: call it off the
/// async runtime.
fn holder_reason(store: &ChannelStore, slug: &str) -> String {
    match store.by_slug(slug) {
        Ok(Some(holder)) => taken_reason(slug, &holder),
        _ => format!("#{slug} is another channel's slug"),
    }
}

/// Why `slug` can't be taken, `holder` being the channel it leads to.
pub(super) fn taken_reason(slug: &str, holder: &ChannelRecord) -> String {
    if holder.archived {
        format!("#{slug} belongs to an archived channel")
    } else if holder.slug != slug {
        format!(
            "#{slug} was #{}'s slug before it was renamed, and still leads there",
            holder.slug
        )
    } else {
        format!("#{slug} is another channel's slug")
    }
}

/// Log the rename of `before` into `after`, if its slug changed.
pub(super) fn log_rename(before: &ChannelRecord, after: &ChannelRecord) {
    if before.slug != after.slug {
        info!(
            channel_id = %after.id,
            from = %before.slug,
            slug = %after.slug,
            "Renamed the channel"
        );
    }
}
