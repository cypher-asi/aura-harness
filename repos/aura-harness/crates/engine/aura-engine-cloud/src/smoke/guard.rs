//! The smoke check's guards: pure checks, tested offline, so a wrong
//! account or a real user's machines stop it before it does anything.

use std::path::{Path, PathBuf};

use aura_core_auth::ZidSession;

use crate::CloudError;

/// Why the smoke check stopped.
#[derive(Debug, thiserror::Error)]
pub enum SmokeError {
    #[error("the smoke check's folder {0} is the user's own Aura folder or inside it; use a dedicated one")]
    UsersHome(PathBuf),
    #[error("the smoke check's folder {0} does not exist")]
    NoHome(PathBuf),
    #[error("not signed in to ZID in the smoke check's folder; run it with --sign-in first")]
    NotSignedIn,
    #[error("signed in as {found}, not the fixture account {expected}; refusing to run")]
    WrongAccount { expected: String, found: String },
    #[error("AURA_SMOKE_ACCOUNT is not set to the fixture account's ZID identity")]
    NoAccount,
    #[error(
        "the account already has machines ({0}); this is not the empty fixture, refusing to run"
    )]
    NotEmpty(String),
    #[error("the Aura API does not offer cloud launches (protocol 1)")]
    NoLaunches,
    #[error("{step} failed: {error}")]
    Step {
        step: &'static str,
        #[source]
        error: CloudError,
    },
    #[error("{step}: {what}")]
    Check { step: &'static str, what: String },
}

impl SmokeError {
    /// Whether a guard refused before anything was asked of the API.
    #[must_use]
    pub const fn is_refusal(&self) -> bool {
        !matches!(self, Self::Step { .. } | Self::Check { .. })
    }
}

/// `home` is a folder of its own: it exists, and is neither `user_aura`
/// (the user's `~/.aura`) nor inside it, nor contains it.
///
/// # Errors
/// [`SmokeError::NoHome`] or [`SmokeError::UsersHome`].
pub fn check_home(home: &Path, user_aura: Option<&Path>) -> Result<(), SmokeError> {
    let home = home
        .canonicalize()
        .map_err(|_| SmokeError::NoHome(home.to_path_buf()))?;
    if let Some(user) = user_aura.and_then(|user| user.canonicalize().ok()) {
        if home.starts_with(&user) || user.starts_with(&home) {
            return Err(SmokeError::UsersHome(home));
        }
    }
    Ok(())
}

/// The signed-in identity is `expected`, the fixture account.
///
/// # Errors
/// [`SmokeError::NoAccount`], [`SmokeError::NotSignedIn`] or
/// [`SmokeError::WrongAccount`].
pub fn check_account(expected: &str, session: Option<&ZidSession>) -> Result<(), SmokeError> {
    let expected = expected.trim();
    if expected.is_empty() {
        return Err(SmokeError::NoAccount);
    }
    let session = session.ok_or(SmokeError::NotSignedIn)?;
    if session.identity_id != expected {
        return Err(SmokeError::WrongAccount {
            expected: expected.to_owned(),
            found: session.identity_id.clone(),
        });
    }
    Ok(())
}

/// The account lists no machines.
///
/// # Errors
/// [`SmokeError::NotEmpty`] naming them.
pub fn check_empty(machines: &[String]) -> Result<(), SmokeError> {
    if machines.is_empty() {
        Ok(())
    } else {
        Err(SmokeError::NotEmpty(machines.join(", ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn session(identity: &str) -> ZidSession {
        ZidSession {
            access_token: "a".into(),
            refresh_token: "r".into(),
            session_id: "s".into(),
            machine_id: "m".into(),
            identity_id: identity.into(),
            email: "fixture@example.invalid".into(),
            expires_at: Utc::now(),
            created_at: Utc::now(),
        }
    }

    #[test]
    fn only_a_dedicated_folder_is_accepted() {
        let user = tempfile::tempdir().unwrap();
        let inside = user.path().join("smoke");
        std::fs::create_dir(&inside).unwrap();
        let own = tempfile::tempdir().unwrap();
        assert!(check_home(own.path(), Some(user.path())).is_ok());
        assert!(check_home(own.path(), None).is_ok());
        assert!(matches!(
            check_home(user.path(), Some(user.path())),
            Err(SmokeError::UsersHome(_))
        ));
        assert!(matches!(
            check_home(&inside, Some(user.path())),
            Err(SmokeError::UsersHome(_))
        ));
        let parent = user.path().parent().unwrap();
        assert!(matches!(
            check_home(parent, Some(user.path())),
            Err(SmokeError::UsersHome(_))
        ));
        let gone = own.path().join("missing");
        assert!(matches!(
            check_home(&gone, None),
            Err(SmokeError::NoHome(_))
        ));
    }

    #[test]
    fn only_the_fixture_account_is_accepted() {
        assert!(check_account("fixture-1", Some(&session("fixture-1"))).is_ok());
        assert!(matches!(
            check_account("fixture-1", Some(&session("real-user"))),
            Err(SmokeError::WrongAccount { .. })
        ));
        assert!(matches!(
            check_account("fixture-1", None),
            Err(SmokeError::NotSignedIn)
        ));
        assert!(matches!(
            check_account("  ", Some(&session(""))),
            Err(SmokeError::NoAccount)
        ));
    }

    #[test]
    fn guards_refuse_and_steps_fail() {
        assert!(SmokeError::NotSignedIn.is_refusal());
        assert!(SmokeError::NotEmpty("a".into()).is_refusal());
        let failed = SmokeError::Check {
            step: "probe",
            what: "x".into(),
        };
        assert!(!failed.is_refusal());
    }

    #[test]
    fn any_machine_stops_the_check() {
        assert!(check_empty(&[]).is_ok());
        let error = check_empty(&["aura-vm-1".into(), "aura-vm-2".into()]).unwrap_err();
        assert!(error.to_string().contains("aura-vm-1, aura-vm-2"));
    }
}
