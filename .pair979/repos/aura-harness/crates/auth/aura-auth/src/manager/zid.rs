//! The ZID sign-in: signing in and out, and a fresh access token.
//!
//! zauth's access tokens last 15 minutes and its refresh tokens rotate:
//! a refresh spends the one it sends, and a spent one sent again ends the
//! whole session. Every aura process over this vault may find the token
//! due at once, so a refresh runs under this process's mutex and the
//! cross-process file lock `auth/locks/zid.lock`, and reads the stored
//! session again under both: the next one in uses what the first kept.

use super::{refresh_lock, AuthManager};
use crate::error::AuthError;
use crate::identity::Identity;
use aura_core_auth::{AuthError as ProviderError, Owner, ZidSession};
use chrono::Utc;
use tracing::info;
use zeroize::Zeroizing;

/// The lock file's name under `auth/locks`; link ids are UUIDs, so it
/// names no link.
const LOCK_NAME: &str = "zid";

/// Count retries under the existing renewal lock. Only transitions and
/// the first repeat are worth logging during a prolonged outage.
#[derive(Default)]
pub(super) struct RefreshTrace {
    last: Option<(&'static str, &'static str)>,
    failures: u64,
}

impl RefreshTrace {
    fn record(&mut self, phase: &'static str, outcome: &'static str, fallback: bool) {
        if self.last != Some((phase, outcome)) || self.failures == 1 {
            info!(
                pid = std::process::id(),
                phase,
                outcome,
                fallback,
                retry = self.failures > 0,
                "zid_startup refresh"
            );
        }
        self.last = Some((phase, outcome));
        if matches!(outcome, "renewed" | "already_fresh" | "rejected") {
            self.failures = 0;
        } else {
            self.failures += 1;
        }
    }
}

impl AuthManager {
    /// The active identity.
    #[must_use]
    pub fn identity(&self) -> Identity {
        self.vault
            .zid_session()
            .map_or(Identity::Local, Identity::Zid)
    }

    /// Owner of links for the active identity.
    #[must_use]
    pub fn owner(&self) -> Owner {
        self.identity().owner()
    }

    /// Sign in to ZID with `email` and `password`, replacing any session
    /// kept here and deleting the old zOS one. Links made while local
    /// stay local until moved with [`Self::move_local_links_to_zid`].
    ///
    /// # Errors
    ///
    /// Propagates provider and storage failures.
    pub async fn login_zid(&self, email: &str, password: &str) -> Result<ZidSession, AuthError> {
        let session = self.zid.login(email, password).await?;
        let _guard = self.zid_refresh.lock().await;
        let lock = self
            .zid_file_lock()
            .await
            .map_err(ProviderError::Unavailable)?;
        let vault = self.vault.clone();
        let saved = session.clone();
        blocking(move || {
            let _lock = lock;
            vault.save_zid_session(&saved)?;
            vault.forget_zos_session();
            Ok(())
        })
        .await?;
        self.note_renewal();
        Ok(session)
    }

    /// Sign out of ZID: end the session at zauth (best-effort) and clear
    /// it here. The user's links are kept but hidden until the same user
    /// signs in again. Returns the previous session.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn logout_zid(&self) -> Result<Option<ZidSession>, AuthError> {
        let _guard = self.zid_refresh.lock().await;
        let lock = self
            .zid_file_lock()
            .await
            .map_err(ProviderError::Unavailable)?;
        let vault = self.vault.clone();
        let session = blocking(move || vault.read_zid_session_now())
            .await
            .unwrap_or_else(|_| self.vault.zid_session());
        if let Some(session) = &session {
            self.zid.logout(session).await;
        }
        let vault = self.vault.clone();
        blocking(move || {
            let _lock = lock;
            vault.clear_zid_session()?;
            vault.forget_zos_session();
            Ok(())
        })
        .await?;
        Ok(session)
    }

    /// The signed-in user's ZID access token, renewed first when it
    /// expires within `margin_secs`; `None` while signed out.
    ///
    /// Only a confirmed end of session signs out here. An inconclusive
    /// renewal keeps the session and can use the token until it expires.
    ///
    /// # Errors
    ///
    /// [`ProviderError::ReauthRequired`] when the session ended, and
    /// [`ProviderError::Unavailable`] when an expired token couldn't be
    /// renewed.
    pub async fn zid_access_token(
        &self,
        margin_secs: i64,
    ) -> Result<Option<Zeroizing<String>>, AuthError> {
        let Some(session) = self.vault.zid_session() else {
            return Ok(None);
        };
        let session = if session.expires_within(Utc::now(), margin_secs) {
            match self.renew_zid(margin_secs).await? {
                Some(session) => session,
                None => return Ok(None),
            }
        } else {
            session
        };
        Ok(Some(Zeroizing::new(session.access_token)))
    }

    /// The stored session, renewed when it is still due under the locks.
    async fn renew_zid(&self, margin_secs: i64) -> Result<Option<ZidSession>, AuthError> {
        let mut trace = self.zid_refresh.lock().await;
        let held = self.zid_file_lock().await;
        let vault = self.vault.clone();
        let Some(session) = blocking(move || vault.read_zid_session_now())
            .await
            .inspect_err(|_| trace.record("reread", "unknown_unreadable", false))?
        else {
            trace.record("reread", "no_usable_session", false);
            return Ok(None);
        };
        let now = Utc::now();
        let phase = if session.expires_at > now {
            "early"
        } else {
            "expired"
        };
        // Without the lock another process may be spending the same
        // refresh token: use the token while it lasts, never refresh.
        let held = match held {
            Ok(lock) => lock,
            Err(why) => {
                trace.record(phase, "lock_unavailable", session.expires_at > now);
                if session.expires_at > now {
                    return Ok(Some(session));
                }
                return Err(ProviderError::Unavailable(why).into());
            }
        };
        if !session.expires_within(now, margin_secs) {
            trace.record(phase, "already_fresh", false);
            return Ok(Some(session));
        }
        self.refresh_stored(session, held, phase, &mut trace).await
    }

    async fn refresh_stored(
        &self,
        session: ZidSession,
        held: aura_exec_merge_queue::FileLock,
        phase: &'static str,
        trace: &mut RefreshTrace,
    ) -> Result<Option<ZidSession>, AuthError> {
        // A cancelled request must not discard a rotated token. Finish the
        // exchange and its vault write under the same lock even if it goes away.
        let zid = self.zid.clone();
        let vault = self.vault.clone();
        let renewals = self.renewals.clone();
        let old = session.clone();
        let result = tokio::spawn(async move {
            let result = zid.refresh(&old).await;
            blocking(move || {
                let _lock = held;
                match &result {
                    Ok(fresh) => vault.save_zid_session(fresh)?,
                    Err(ProviderError::ReauthRequired(_)) => vault.clear_zid_session()?,
                    Err(_) => return Ok(result),
                }
                renewals.send_modify(|n| *n = n.wrapping_add(1));
                Ok(result)
            })
            .await
        })
        .await
        .map_err(|_| ProviderError::Unavailable("ZID renewal interrupted".into()))?
        .inspect_err(|_| trace.record(phase, "save_failed", false))?;
        match result {
            Ok(fresh) => {
                trace.record(phase, "renewed", false);
                Ok(Some(fresh))
            }
            Err(ProviderError::ReauthRequired(reason)) => {
                trace.record(phase, "rejected", false);
                Err(ProviderError::ReauthRequired(reason).into())
            }
            Err(error) => {
                let outcome = match &error {
                    ProviderError::Unavailable(_) => "transient",
                    ProviderError::Rejected { .. } => "provider_refused",
                    _ => "unknown_failure",
                };
                let fallback = session.expires_at > Utc::now();
                trace.record(phase, outcome, fallback);
                if fallback {
                    Ok(Some(session))
                } else {
                    Err(error.into())
                }
            }
        }
    }

    /// The cross-process ZID refresh lock, waited for as long as a
    /// refresh may take; why it couldn't be had.
    async fn zid_file_lock(&self) -> Result<aura_exec_merge_queue::FileLock, String> {
        let path = refresh_lock::lock_path(self.vault.root(), LOCK_NAME);
        refresh_lock::lock(path, refresh_lock::REFRESH_LOCK_WAIT).await
    }
}

/// Run vault work, which may wait on the keyring, off the runtime.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, AuthError> + Send + 'static,
) -> Result<T, AuthError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| AuthError::CredentialKeyring(format!("the keyring task failed: {e}")))?
}
