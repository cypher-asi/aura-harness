//! Subscription links in the index.
//!
//! An owner may link several accounts of a provider that
//! [allows several](ProviderKind::allows_several); the model layer routes
//! between them in the order they were linked. Signing in to an account
//! that is already linked (same provider and subject) replaces that link
//! in its place. A provider that allows one link keeps only the newest.

use super::Vault;
use crate::error::AuthError;
use aura_core_auth::{LinkedAccount, OAuthTokens, Owner, ProviderKind};

/// Whether `a` and `b` are links to the same account, so one replaces the
/// other: the same owner and provider, and the same subject unless the
/// provider allows one link only.
fn same_account(a: &LinkedAccount, b: &LinkedAccount) -> bool {
    a.owner == b.owner
        && a.provider == b.provider
        && (a.subject == b.subject || !a.provider.allows_several())
}

impl Vault {
    /// Every link owned by `owner`, in the order they were linked.
    #[must_use]
    pub fn links_for(&self, owner: &Owner) -> Vec<LinkedAccount> {
        self.load_index()
            .links
            .into_iter()
            .filter(|l| &l.owner == owner)
            .collect()
    }

    /// `owner`'s links to `provider`, in the order they were linked.
    #[must_use]
    pub fn links_of(&self, owner: &Owner, provider: ProviderKind) -> Vec<LinkedAccount> {
        self.links_for(owner)
            .into_iter()
            .filter(|l| l.provider == provider)
            .collect()
    }

    /// `owner`'s first usable link to `provider`, else its first link.
    #[must_use]
    pub fn link(&self, owner: &Owner, provider: ProviderKind) -> Option<LinkedAccount> {
        let links = self.links_of(owner, provider);
        links
            .iter()
            .find(|l| l.usable())
            .or_else(|| links.first())
            .cloned()
    }

    /// `owner`'s link with id `id`.
    #[must_use]
    pub fn link_by_id(&self, owner: &Owner, id: &str) -> Option<LinkedAccount> {
        self.links_for(owner).into_iter().find(|l| l.id == id)
    }

    /// Insert `link` and store its tokens. A link to the same account is
    /// replaced in its place and its secret deleted; a new account goes
    /// last.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub fn put_link(&self, link: &LinkedAccount, tokens: &OAuthTokens) -> Result<(), AuthError> {
        self.save_link_tokens(link, link.expires_at, tokens)?;
        let replaced = self.update_index(|index| {
            let same = |l: &LinkedAccount| l.id == link.id || same_account(l, link);
            let at = index.links.iter().position(same);
            let replaced: Vec<LinkedAccount> = index
                .links
                .iter()
                .filter(|l| same(l) && l.id != link.id)
                .cloned()
                .collect();
            index.links.retain(|l| !same(l));
            index
                .links
                .insert(at.unwrap_or(index.links.len()), link.clone());
            replaced
        })?;
        for old in replaced {
            let _ = self.clear_tokens(&old);
        }
        Ok(())
    }

    /// Update non-secret metadata for an existing link.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub fn update_link(&self, link: &LinkedAccount) -> Result<(), AuthError> {
        self.update_index(|index| {
            if let Some(existing) = index.links.iter_mut().find(|l| l.id == link.id) {
                *existing = link.clone();
            }
        })
    }

    /// Delete `link` and its tokens.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub fn remove_link(&self, link: &LinkedAccount) -> Result<(), AuthError> {
        self.clear_tokens(link)?;
        self.update_index(|index| index.links.retain(|l| l.id != link.id))
    }

    /// Reassign every link owned by `from` to `to`. A link to an account
    /// `to` already has loses and is deleted. Returns how many links
    /// moved.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub fn move_links(&self, from: &Owner, to: &Owner) -> Result<usize, AuthError> {
        let (moved, dropped) = self.update_index(|index| {
            let taken: Vec<LinkedAccount> = index
                .links
                .iter()
                .filter(|l| &l.owner == to)
                .cloned()
                .collect();
            let mut moved = 0;
            let mut dropped = Vec::new();
            for link in &mut index.links {
                if &link.owner != from {
                    continue;
                }
                let mut as_to = link.clone();
                as_to.owner = to.clone();
                if taken.iter().any(|t| same_account(t, &as_to)) {
                    dropped.push(link.clone());
                } else {
                    link.owner = to.clone();
                    moved += 1;
                }
            }
            index
                .links
                .retain(|l| !dropped.iter().any(|d| d.id == l.id));
            (moved, dropped)
        })?;
        for link in dropped {
            let _ = self.clear_tokens(&link);
        }
        Ok(moved)
    }
}

/// The index's links that still parse. A link of an owner or provider
/// this build no longer has (one owned by a zOS user) is dropped, not
/// migrated, and the rest of the index is kept.
pub(super) fn readable<'de, D>(deserializer: D) -> Result<Vec<LinkedAccount>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw: Vec<serde_json::Value> = serde::Deserialize::deserialize(deserializer)?;
    let total = raw.len();
    let links: Vec<LinkedAccount> = raw
        .into_iter()
        .filter_map(|value| serde_json::from_value(value).ok())
        .collect();
    if links.len() < total {
        tracing::warn!(
            dropped = total - links.len(),
            "Dropped plan links this version can't read (zOS-owned links aren't migrated)"
        );
    }
    Ok(links)
}
