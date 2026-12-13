//! The GitHub App (`crate::github`): its id, private key and OAuth
//! client. aura-api holds all four; a hub never sees any of them.

use super::env::Env;
use super::{ConfigError, Secret};

/// The variables of the GitHub App, all set or none.
pub const GITHUB_VARS: [&str; 4] = [
    "AURA_API_GITHUB_APP_ID",
    "AURA_API_GITHUB_APP_PRIVATE_KEY",
    "AURA_API_GITHUB_CLIENT_ID",
    "AURA_API_GITHUB_CLIENT_SECRET",
];

/// Aura's one GitHub App.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubAppConfig {
    /// The App's numeric id (`AURA_API_GITHUB_APP_ID`): its JWTs' `iss`,
    /// and what a ruleset pins the queue's status check to.
    pub app_id: u64,
    /// The App's private key, the PEM text itself
    /// (`AURA_API_GITHUB_APP_PRIVATE_KEY`), PKCS#1 as GitHub gives it or
    /// PKCS#8. Literal `\n` escapes read as newlines.
    pub private_key: Secret,
    /// The App's OAuth client id (`AURA_API_GITHUB_CLIENT_ID`); not secret.
    pub client_id: String,
    /// The App's OAuth client secret (`AURA_API_GITHUB_CLIENT_SECRET`),
    /// which also keys the HMAC of the connect flow's signed state.
    pub client_secret: Secret,
}

/// The GitHub App settings: `None` with none of [`GITHUB_VARS`] set,
/// and the GitHub routes answer 503.
///
/// # Errors
/// [`ConfigError::Missing`] naming the first unset variable when only
/// some are set; [`ConfigError::Invalid`] for an id that isn't a number
/// or a key that isn't an RSA private key.
pub(super) fn github<F: Fn(&str) -> Option<String>>(
    env: &Env<F>,
) -> Result<Option<GithubAppConfig>, ConfigError> {
    let values = GITHUB_VARS.map(|var| env.text(var));
    if values.iter().all(Option::is_none) {
        return Ok(None);
    }
    let [Some(app_id), Some(key), Some(client_id), Some(secret)] = values else {
        let missing = GITHUB_VARS
            .iter()
            .zip(&values)
            .find_map(|(var, value)| value.is_none().then_some(*var))
            .unwrap_or(GITHUB_VARS[0]);
        return Err(ConfigError::Missing {
            var: missing,
            why: "the GitHub App needs all four AURA_API_GITHUB_* variables",
        });
    };
    let app_id = app_id
        .parse::<u64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| ConfigError::Invalid {
            var: "AURA_API_GITHUB_APP_ID",
            why: "must be the App's numeric id".to_string(),
        })?;
    let private_key = Secret::new(key.replace("\\n", "\n"));
    crate::github::AppKey::from_pem(app_id, private_key.expose()).map_err(|why| {
        ConfigError::Invalid {
            var: "AURA_API_GITHUB_APP_PRIVATE_KEY",
            why: why.to_string(),
        }
    })?;
    Ok(Some(GithubAppConfig {
        app_id,
        private_key,
        client_id,
        client_secret: Secret::new(secret),
    }))
}
