//! The smoke check's guards: pure checks, tested offline, so a wrong
//! account stops it before it does anything, and it only ever counts or
//! cleans the one machine it launched, never one the account already had.

use std::path::{Path, PathBuf};

use aura_core_auth::ZidSession;

use crate::CloudError;

/// Why the smoke check stopped.
#[derive(Debug, thiserror::Error)]
pub enum SmokeError {
    #[error("the smoke check's folder {0} is the user's own Aura folder or inside it; use a dedicated one, or leave AURA_SMOKE_HOME unset to use the app's sign-in")]
    UsersHome(PathBuf),
    #[error("the smoke check's folder {0} does not exist")]
    NoHome(PathBuf),
    #[error("not signed in to ZID; sign in in the Aura app (or run with --sign-in for a dedicated AURA_SMOKE_HOME) first")]
    NotSignedIn,
    #[error("signed in as {found}, not the account {expected} AURA_SMOKE_ACCOUNT names; refusing to run")]
    WrongAccount { expected: String, found: String },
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
    #[error("{failure}; {}", cleanup_note(.machine, *.cleaned))]
    AfterLaunch {
        machine: String,
        failure: Box<SmokeError>,
        cleaned: bool,
    },
}

fn cleanup_note(machine: &str, cleaned: bool) -> String {
    if cleaned {
        format!("the smoke check destroyed its machine {machine}")
    } else {
        format!(
            "its machine {machine} may still exist: destroy it from the Aura app, or leave it to the API's sweeper"
        )
    }
}

impl SmokeError {
    /// Whether a guard refused before anything was asked of the API.
    #[must_use]
    pub const fn is_refusal(&self) -> bool {
        !matches!(
            self,
            Self::Step { .. } | Self::Check { .. } | Self::AfterLaunch { .. }
        )
    }
}

/// `home` is a folder of its own: it exists, and is neither `user_aura`
/// (the user's `~/.aura`) nor inside it, nor contains it. Only checked
/// for a dedicated `AURA_SMOKE_HOME`; without one the check uses the
/// app's own sign-in on purpose.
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

/// Someone is signed in, and is `expected` when the run pins an account.
///
/// # Errors
/// [`SmokeError::NotSignedIn`] or [`SmokeError::WrongAccount`].
pub fn check_account(
    expected: Option<&str>,
    session: Option<&ZidSession>,
) -> Result<(), SmokeError> {
    let session = session.ok_or(SmokeError::NotSignedIn)?;
    match expected.map(str::trim).filter(|e| !e.is_empty()) {
        Some(expected) if session.identity_id != expected => Err(SmokeError::WrongAccount {
            expected: expected.to_owned(),
            found: session.identity_id.clone(),
        }),
        _ => Ok(()),
    }
}

/// The launched `machine` was not among those listed `before` it: the
/// smoke check made it, so it may destroy it.
///
/// # Errors
/// [`SmokeError::Check`] naming the machine.
pub fn check_new(before: &[String], machine: &str) -> Result<(), SmokeError> {
    if before.iter().any(|name| name == machine) {
        return Err(SmokeError::Check {
            step: "launch",
            what: format!(
                "the launch returned {machine}, which the account already had; it is left alone"
            ),
        });
    }
    Ok(())
}

/// The smoke check's `machine` is no longer listed `after` its destroy.
/// Every other machine is the account's own and not looked at.
///
/// # Errors
/// [`SmokeError::Check`] naming the machine.
pub fn check_gone(after: &[String], machine: &str) -> Result<(), SmokeError> {
    if after.iter().any(|name| name == machine) {
        return Err(SmokeError::Check {
            step: "after destroy",
            what: format!("{machine} is still listed"),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests;
