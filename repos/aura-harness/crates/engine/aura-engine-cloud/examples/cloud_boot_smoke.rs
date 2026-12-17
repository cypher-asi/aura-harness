//! The live smoke check of cloud launch, for an operator on the disposable
//! fixture account only (`docs/cloud-boot/testing.md`, section 5). Run it
//! through `scripts/cloud-boot-smoke.sh`, never directly in CI.
//!
//! `AURA_SMOKE_HOME` is the dedicated folder its sign-in lives in, and
//! `AURA_SMOKE_ACCOUNT` the fixture's ZID identity. With `--sign-in` it
//! signs that folder in (email in `AURA_SMOKE_EMAIL`, password in
//! `AURA_SMOKE_PASSWORD`) and stops; without it, it runs the check.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use aura_auth::{AuthManager, Vault, ZidIdentity};
use aura_engine_cloud::smoke::{self, check_home, SmokeError};

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn manager() -> Result<Arc<AuthManager>, String> {
    let home = PathBuf::from(env("AURA_SMOKE_HOME").ok_or("AURA_SMOKE_HOME is not set")?);
    let user_aura = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".aura"));
    check_home(&home, user_aura.as_deref()).map_err(|e| e.to_string())?;
    let zid = ZidIdentity::new().map_err(|e| e.to_string())?;
    Ok(Arc::new(AuthManager::with_identity(
        Vault::files_at(home),
        Arc::new(zid),
    )))
}

async fn sign_in(auth: &AuthManager) -> Result<(), String> {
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
    let account = env("AURA_SMOKE_ACCOUNT").unwrap_or_default();
    let install = env("AURA_SMOKE_INSTALL").unwrap_or_else(|| "cloud-boot-smoke".into());
    let steps = smoke::run(auth, &account, &install, |step| {
        println!("ok   {:<18} {:>7} ms", step.step, step.ms);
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
            // A failed launch names its id; the API's sweeper cleans it.
            eprintln!("FAILED {error}");
            ExitCode::FAILURE
        }
    }
}
