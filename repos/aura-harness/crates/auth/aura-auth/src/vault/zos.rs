//! The zOS session: kept for [`ZOS_SESSION_TTL`], then served stale while
//! one background read refreshes it.
//!
//! [`Vault::zos_session`] is asked on every `owner()`, from async tasks
//! and the UI loop, so only the first read of a process waits on the
//! keyring (at most its limit). A read that began before a sign-in or
//! sign-out never puts back what that replaced: `zos_generation` changes
//! with each.

use super::{Read, Vault, ZOS_SESSION_TTL};
use crate::error::AuthError;
use aura_core_auth::StoredSession;
use std::time::Instant;
use tracing::{debug, warn};

impl Vault {
    /// The stored zOS session, if any.
    #[must_use]
    pub fn zos_session(&self) -> Option<StoredSession> {
        let raw = self.zos_raw()?;
        match serde_json::from_str::<StoredSession>(&raw) {
            Ok(session) => Some(session),
            Err(e) => {
                warn!(error = %e, "Stored zOS credentials have invalid format");
                None
            }
        }
    }

    fn zos_raw(&self) -> Option<String> {
        let mut kept = self.kept();
        match kept.zos.clone() {
            Some((read_at, raw)) if read_at.elapsed() < ZOS_SESSION_TTL => raw,
            Some((_, raw)) if self.keyring.is_some() => {
                if !kept.zos_refreshing {
                    kept.zos_refreshing = true;
                    let generation = kept.zos_generation;
                    drop(kept);
                    self.refresh_zos_in_background(generation);
                }
                raw
            }
            previous => {
                let generation = kept.zos_generation;
                drop(kept);
                let read = self.zos_slot().read();
                let mut kept = self.kept();
                let raw = match read {
                    Read::Found(raw) => Some(raw),
                    Read::Absent => None,
                    // Unknown: keep what was read before; with nothing
                    // before, say signed out for now and ask again later.
                    Read::Unanswered(reason) => {
                        debug!(%reason, "zOS session unanswered");
                        previous?.1
                    }
                };
                if kept.zos_generation == generation {
                    kept.zos = Some((Instant::now(), raw.clone()));
                }
                raw
            }
        }
    }

    fn refresh_zos_in_background(&self, generation: u64) {
        let vault = self.clone();
        let started = std::thread::Builder::new()
            .name("aura-zos-session".into())
            .spawn(move || vault.finish_zos_refresh(generation));
        if let Err(e) = started {
            warn!(error = %e, "Could not start reading the zOS session; trying again later");
            self.kept().zos_refreshing = false;
        }
    }

    /// Keep what a background read found, unless a sign-in or sign-out
    /// since it began (`generation`) replaced it.
    pub(super) fn finish_zos_refresh(&self, generation: u64) {
        let read = self.zos_slot().read();
        let mut kept = self.kept();
        kept.zos_refreshing = false;
        if kept.zos_generation != generation {
            return;
        }
        let now = Instant::now();
        match read {
            Read::Found(raw) => kept.zos = Some((now, Some(raw))),
            Read::Absent => kept.zos = Some((now, None)),
            Read::Unanswered(reason) => {
                debug!(%reason, "zOS session unanswered; keeping the one read before");
                if let Some((read_at, _)) = &mut kept.zos {
                    *read_at = now;
                }
            }
        }
    }

    /// Persist the zOS session.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub fn save_zos_session(&self, session: &StoredSession) -> Result<(), AuthError> {
        let raw = serde_json::to_string(session)?;
        self.zos_slot().save(&raw)?;
        let mut kept = self.kept();
        kept.zos_generation += 1;
        kept.zos = Some((Instant::now(), Some(raw)));
        Ok(())
    }

    /// Remove the zOS session. Linked subscriptions are kept.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub fn clear_zos_session(&self) -> Result<(), AuthError> {
        self.zos_slot().clear()?;
        let mut kept = self.kept();
        kept.zos_generation += 1;
        kept.zos = Some((Instant::now(), None));
        Ok(())
    }

    /// Make the kept zOS session older than its TTL.
    #[cfg(test)]
    pub(crate) fn age_zos_session(&self) {
        let mut kept = self.kept();
        if let Some((read_at, _)) = &mut kept.zos {
            let aged = ZOS_SESSION_TTL + std::time::Duration::from_secs(1);
            if let Some(then) = Instant::now().checked_sub(aged) {
                *read_at = then;
            }
        }
    }
}
