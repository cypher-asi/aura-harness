//! The live smoke check of cloud launch, run on the signed-in user's own
//! account (`docs/cloud-boot/testing.md`, section 5). Run it through
//! `scripts/cloud-boot-smoke.sh`, never in CI.
//!
//! By default it uses the Aura app's own sign-in (`~/.aura`), so nothing
//! is typed or passed: sign in in the app, then run it. It launches one
//! new machine, checks it, destroys it, and leaves every other machine of
//! the account alone.
//!
//! - `AURA_SMOKE_ACCOUNT`: optional; the ZID identity the session must be.
//! - `AURA_SMOKE_INSTALL`: optional `aura.install` label (default
//!   `cloud-boot-smoke`).
//! - `AURA_SMOKE_HOME`: optional dedicated folder to sign in from instead
//!   of `~/.aura`. With `--sign-in` it signs that folder in (email in
//!   `AURA_SMOKE_EMAIL`, password in `AURA_SMOKE_PASSWORD`) and stops.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use aura_auth::{AuthManager, Vault, ZidIdentity};
use aura_engine_cloud::smoke::{self, check_home, Smoke, SmokeError};

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

/// The vault: a dedicated `AURA_SMOKE_HOME`, else the app's own.
fn vault() -> Result<Vault, String> {
    let Some(home) = env("AURA_SMOKE_HOME") else {
        return Vault::default_location().map_err(|e| e.to_string());
    };
    let home = PathBuf::from(home);
    let user_aura = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".aura"));
    check_home(&home, user_aura.as_deref()).map_err(|e| e.to_string())?;
    Ok(Vault::files_at(home))
}

fn manager() -> Result<Arc<AuthManager>, String> {
    let zid = ZidIdentity::new().map_err(|e| e.to_string())?;
    Ok(Arc::new(AuthManager::with_identity(
        vault()?,
        Arc::new(zid),
    )))
}

async fn sign_in(auth: &AuthManager) -> Result<(), String> {
    if env("AURA_SMOKE_HOME").is_none() {
        return Err("--sign-in is only for a dedicated AURA_SMOKE_HOME; without one, sign in in the Aura app".into());
    }
    let email = env("AURA_SMOKE_EMAIL").ok_or("AURA_SMOKE_EMAIL is not set")?;
    let password = env("AURA_SMOKE_PASSWORD").ok_or("AURA_SMOKE_PASSWORD is not set")?;
    let session = auth
        .login_zid(&email, &password)
        .await
        .map_err(|e| e.to_string())?;
    println!("signed in as identity {}", session.identity_id);
    Ok(())
}

async fn check(auth: Arc<AuthManager>) -> Result<(), SmokeError> {
    if let Some(session) = auth.vault().zid_session() {
        println!(
            "account      {} (identity {})",
            session.email, session.identity_id
        );
    }
    let account = env("AURA_SMOKE_ACCOUNT");
    let install = env("AURA_SMOKE_INSTALL").unwrap_or_else(|| "cloud-boot-smoke".into());
    let agent = smoke::throwaway_agent();
    let run = Smoke {
        account: account.as_deref(),
        agent: &agent,
        install: &install,
    };
    let steps = smoke::run(auth, run, |step| {
        println!("ok   {:<22} {:>7} ms", step.step, step.ms);
    })
    .await?;
    let total: u128 = steps.iter().map(|s| s.ms).sum();
    println!("passed in {total} ms");
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    let auth = match manager() {
        Ok(auth) => auth,
        Err(error) => {
            eprintln!("refused: {error}");
            return ExitCode::from(2);
        }
    };
    if std::env::args().any(|a| a == "--sign-in") {
        return match sign_in(&auth).await {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sign-in failed: {error}");
                ExitCode::from(2)
            }
        };
    }
    match check(auth).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.is_refusal() => {
            eprintln!("refused: {error}");
            ExitCode::from(2)
        }
        Err(error) => {
            eprintln!("FAILED {error}");
            ExitCode::FAILURE
        }
    }
}
