//! Lago and Stripe secrets from `.secrets/*.json`, else the environment.
//!
//! No type here derives `Debug`: they hold keys.

use std::path::Path;

use serde::Deserialize;

use super::env_opt;

/// Where a secrets file may be, relative to the working directory.
const SECRET_DIRS: [&str; 4] = [
    ".secrets",
    "z-billing/.secrets",
    "z-billing/service/.secrets",
    "../.secrets",
];

/// Lago's connection settings.
#[derive(Deserialize, Default)]
pub(super) struct LagoSecrets {
    #[serde(default)]
    pub api_url: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub organization_id: Option<String>,
    #[serde(default)]
    pub webhook_secret: Option<String>,
}

/// Stripe's keys.
#[derive(Deserialize, Default)]
pub(super) struct StripeSecrets {
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub webhook_secret: Option<String>,
}

/// Lago's settings from `lago.json`, else `LAGO_*`.
pub(super) fn load_lago() -> LagoSecrets {
    load_file("lago.json").unwrap_or_else(|| LagoSecrets {
        api_url: env_opt("LAGO_API_URL"),
        api_key: env_opt("LAGO_API_KEY"),
        organization_id: env_opt("LAGO_ORGANIZATION_ID"),
        webhook_secret: env_opt("LAGO_WEBHOOK_SECRET"),
    })
}

/// Stripe's keys from `stripe.json`, else `STRIPE_*`.
pub(super) fn load_stripe() -> StripeSecrets {
    load_file("stripe.json").unwrap_or_else(|| StripeSecrets {
        api_key: env_opt("STRIPE_API_KEY"),
        webhook_secret: env_opt("STRIPE_WEBHOOK_SECRET"),
    })
}

/// The first `name` in [`SECRET_DIRS`] that exists and parses. A file that
/// exists but doesn't parse is logged (without its contents) and skipped.
fn load_file<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    SECRET_DIRS.iter().find_map(|dir| {
        let path = Path::new(dir).join(name);
        let contents = std::fs::read_to_string(&path).ok()?;
        match serde_json::from_str(&contents) {
            Ok(secrets) => {
                tracing::info!(path = %path.display(), "Loaded secrets from file");
                Some(secrets)
            }
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "Secrets file doesn't parse; skipped");
                None
            }
        }
    })
}
