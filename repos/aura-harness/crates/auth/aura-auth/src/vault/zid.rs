//! The zID session: kept for [`ZID_SESSION_TTL`], then served stale while
//! one background read refreshes it.
//!
//! [`Vault::zid_session`] is asked on every `owner()`, from async tasks
//! and the UI loop, so only the first read of a process waits on the
//! keyring (at most its limit). A read that began before a sign-in or
//! sign-out never puts back what that replaced: `zid_generation` changes
//! with each.

use super::{Read, Vault, ZID_SESSION_TTL};
use crate::error::AuthError;
use aura_core_auth::ZidSession;
use std::time::Instant;
use tracing::{debug, warn};

impl Vault {
    /// The stored zID session, if any.
    #[must_use]
    pub fn zid_session(&self) -> Option<ZidSession> {
        let raw = self.zid_raw()?;
        match serde_json::from_str::<ZidSession>(&raw) {
            Ok(session) => Some(session),
            Err(e) => {
                warn!(error = %e, "Stored zID credentials have invalid format");
                None
            }
        }
    }

    fn zid_raw(&self) -> Option<String> {
        let mut kept = self.kept();
        match kept.zid.clone() {
            Some((read_at, raw)) if read_at.elapsed() < ZID_SESSION_TTL => raw,
            Some((_, raw)) if self.keyring.is_some() => {
                if !kept.zid_refreshing {
                    kept.zid_refreshing = true;
                    let generation = kept.zid_generation;
                    drop(kept);
                    self.refresh_zid_in_background(generation);
                }
                raw
            }
            previous => {
                let generation = kept.zid_generation;
                drop(kept);
                let read = self.zid_slot().read();
                let mut kept = self.kept();
                let raw = match read {
                    Read::Found(raw) => Some(raw),
                    Read::Absent => None,
                    // Unknown: keep what was read before; with nothing
                    // before, say signed out for now and ask again later.
                    Read::Unanswered(reason) => {
                        debug!(%reason, "zID session unanswered");
                        previous?.1
                    }
                };
                if kept.zid_generation == generation {
                    kept.zid = Some((Instant::now(), raw.clone()));
                }
                raw
            }
        }
    }

    fn refresh_zid_in_background(&self, generation: u64) {
        let vault = self.clone();
        let started = std::thread::Builder::new()
            .name("aura-zid-session".into())
            .spawn(move || vault.finish_zid_refresh(generation));
        if let Err(e) = started {
            warn!(error = %e, "Could not start reading the zID session; trying again later");
            self.kept().zid_refreshing = false;
        }
    }

    /// Keep what a background read found, unless a sign-in or sign-out
    /// since it began (`generation`) replaced it.
    pub(super) fn finish_zid_refresh(&self, generation: u64) {
        let read = self.zid_slot().read();
        let mut kept = self.kept();
        kept.zid_refreshing = false;
        if kept.zid_generation != generation {
            return;
        }
        let now = Instant::now();
        match read {
            Read::Found(raw) => kept.zid = Some((now, Some(raw))),
            Read::Absent => kept.zid = Some((now, None)),
            Read::Unanswered(reason) => {
                debug!(%reason, "zID session unanswered; keeping the one read before");
                if let Some((read_at, _)) = &mut kept.zid {
                    *read_at = now;
                }
            }
        }
    }

    /// The stored zID session read now, past what is kept: for a refresh,
    /// which must see what another process wrote.
    ///
    /// # Errors
    ///
    /// [`AuthError::CredentialKeyring`] when the keyring didn't answer,
    /// so whether a session is stored is unknown.
    pub fn read_zid_session_now(&self) -> Result<Option<ZidSession>, AuthError> {
        let generation = self.kept().zid_generation;
        let raw = match self.zid_slot().read() {
            Read::Found(raw) => Some(raw),
            Read::Absent => None,
            Read::Unanswered(reason) => return Err(AuthError::CredentialKeyring(reason)),
        };
        let mut kept = self.kept();
        if kept.zid_generation == generation {
            kept.zid = Some((Instant::now(), raw.clone()));
        }
        drop(kept);
        Ok(raw.and_then(|raw| serde_json::from_str(&raw).ok()))
    }

    /// Delete the zOS session kept before zID, if it is still there. It
    /// is never read: zOS sign-ins aren't migrated.
    pub fn forget_zos_session(&self) {
        if let Err(e) = self.zos_slot().clear() {
            debug!(error = %e, "The old zOS session could not be deleted");
        }
    }

    /// Persist the zID session.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub fn save_zid_session(&self, session: &ZidSession) -> Result<(), AuthError> {
        let raw = serde_json::to_string(session)?;
        self.zid_slot().save(&raw)?;
        let mut kept = self.kept();
        kept.zid_generation += 1;
        kept.zid = Some((Instant::now(), Some(raw)));
        Ok(())
    }

    /// Remove the zID session. Linked subscriptions are kept.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub fn clear_zid_session(&self) -> Result<(), AuthError> {
        self.zid_slot().clear()?;
        let mut kept = self.kept();
        kept.zid_generation += 1;
        kept.zid = Some((Instant::now(), None));
        Ok(())
    }

    /// Make the kept zID session older than its TTL.
    #[cfg(test)]
    pub(crate) fn age_zid_session(&self) {
        let mut kept = self.kept();
        if let Some((read_at, _)) = &mut kept.zid {
            let aged = ZID_SESSION_TTL + std::time::Duration::from_secs(1);
            if let Some(then) = Instant::now().checked_sub(aged) {
                *read_at = then;
            }
        }
    }
}
