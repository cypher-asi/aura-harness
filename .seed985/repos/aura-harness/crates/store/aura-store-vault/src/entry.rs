//! An entry's metadata: [`EntryMeta`] as stored, [`NewMeta`] as given,
//! [`CloudDelivery`] and [`EntryStatus`]. None of it is secret.

use crate::error::VaultError;
use crate::name::EntryName;
use crate::policy::Policy;
use crate::value::{SecretKind, SecretValue};
use serde::{Deserialize, Serialize};

/// A token expiring within this long shows as a warning.
pub const EXPIRING_WITHIN_MS: u64 = 7 * 24 * 60 * 60 * 1000;

/// The longest label, in characters.
pub const MAX_LABEL_CHARS: usize = 200;

/// How an entry may reach a cloud machine. No value ever reaches one in
/// the clear.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum CloudDelivery {
    /// It never does: account-level credentials.
    #[default]
    Never,
    /// A boxd placeholder in `env`, replaced in headers to `hosts` only:
    /// narrow tokens the machine sends itself.
    HostBound {
        /// The environment variable holding the placeholder
        env: String,
        /// The hosts the value is sent to
        hosts: Vec<String>,
    },
    /// The machine's tool calls run on the hub instead.
    Proxy,
}

impl CloudDelivery {
    fn problem(&self) -> Option<&'static str> {
        let Self::HostBound { env, hosts } = self else {
            return None;
        };
        let env_ok = env.starts_with(|c: char| c.is_ascii_uppercase() || c == '_')
            && env
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
        if !env_ok {
            return Some("a host-bound entry needs an environment variable name in A-Z, 0-9 and _");
        }
        if hosts.is_empty() || hosts.iter().any(|host| host.trim().is_empty()) {
            return Some("a host-bound entry needs at least one host");
        }
        None
    }
}

/// What the caller says about an entry on creating or updating it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewMeta {
    /// A label for the panel.
    pub label: String,
    /// Who may use it; `None` is [`Policy::default_for`] its name on
    /// creating, and the policy it has on updating.
    pub policy: Option<Policy>,
    /// How it may reach a cloud machine.
    pub cloud: CloudDelivery,
    /// When it expires; a token's own expiry when `None`.
    pub expires_at_ms: Option<u64>,
}

impl NewMeta {
    /// Metadata with `label` and the defaults.
    #[must_use]
    pub fn labelled(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ..Self::default()
        }
    }

    pub(crate) fn check(&self, name: &EntryName) -> Result<(), VaultError> {
        let reason = if self.label.chars().count() > MAX_LABEL_CHARS {
            Some("the label is longer than 200 characters")
        } else {
            self.cloud.problem()
        };
        match reason {
            Some(reason) => Err(VaultError::InvalidMeta {
                name: name.clone(),
                reason,
            }),
            None => Ok(()),
        }
    }
}

/// An entry as stored: everything but its value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryMeta {
    /// Its name
    pub name: EntryName,
    /// What it holds
    pub kind: SecretKind,
    /// Its label
    #[serde(default)]
    pub label: String,
    /// Who may use it
    pub policy: Policy,
    /// How it may reach a cloud machine
    #[serde(default)]
    pub cloud: CloudDelivery,
    /// 1 when created, one more on each rotation
    pub version: u64,
    /// 8 hex characters of a keyed hash of the value, to tell values
    /// apart without showing them. It changes on `rekey`.
    pub fingerprint: String,
    /// When it was created
    pub created_ms: u64,
    /// When it last changed
    pub updated_ms: u64,
    /// When its value was last rotated
    #[serde(default)]
    pub rotated_ms: Option<u64>,
    /// When it was last used, to the minute
    #[serde(default)]
    pub last_used_ms: Option<u64>,
    /// When it expires
    #[serde(default)]
    pub expires_at_ms: Option<u64>,
}

impl EntryMeta {
    /// A new entry, at version 1.
    pub(crate) fn create(
        name: &EntryName,
        value: &SecretValue,
        meta: NewMeta,
        fingerprint: String,
        now_ms: u64,
    ) -> Self {
        Self {
            name: name.clone(),
            kind: value.kind(),
            label: meta.label,
            policy: meta.policy.unwrap_or_else(|| Policy::default_for(name)),
            cloud: meta.cloud,
            version: 1,
            fingerprint,
            created_ms: now_ms,
            updated_ms: now_ms,
            rotated_ms: None,
            last_used_ms: None,
            expires_at_ms: meta.expires_at_ms.or_else(|| value.expires_at_ms()),
        }
    }

    /// The entry with `value` as its next version.
    pub(crate) fn rotated(&self, value: &SecretValue, fingerprint: String, now_ms: u64) -> Self {
        Self {
            kind: value.kind(),
            version: self.version + 1,
            fingerprint,
            updated_ms: now_ms,
            rotated_ms: Some(now_ms),
            expires_at_ms: value.expires_at_ms(),
            ..self.clone()
        }
    }

    /// The entry with `meta`'s label, policy, delivery and expiry.
    pub(crate) fn updated(&self, meta: NewMeta, now_ms: u64) -> Self {
        Self {
            label: meta.label,
            policy: meta.policy.unwrap_or_else(|| self.policy.clone()),
            cloud: meta.cloud,
            expires_at_ms: meta.expires_at_ms.or(self.expires_at_ms),
            updated_ms: now_ms,
            ..self.clone()
        }
    }

    /// Whether it is fine, expiring or expired at `now_ms`.
    #[must_use]
    pub fn status(&self, now_ms: u64) -> EntryStatus {
        match self.expires_at_ms {
            Some(at) if at <= now_ms => EntryStatus::Expired,
            Some(at) if at - now_ms <= EXPIRING_WITHIN_MS => EntryStatus::Expiring,
            _ => EntryStatus::Ok,
        }
    }
}

/// How an entry stands, for the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryStatus {
    /// Usable.
    Ok,
    /// It expires within 7 days.
    Expiring,
    /// It has expired; the integration shows as misconfigured.
    Expired,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name() -> EntryName {
        EntryName::integration("runpod").unwrap()
    }

    fn entry(expires_at_ms: Option<u64>) -> EntryMeta {
        let value = SecretValue::token("t", expires_at_ms);
        EntryMeta::create(&name(), &value, NewMeta::default(), "00".repeat(4), 10)
    }

    #[test]
    fn a_token_expiry_drives_the_status() {
        let now = 1_000_000;
        assert_eq!(entry(None).status(now), EntryStatus::Ok);
        assert_eq!(entry(Some(now)).status(now), EntryStatus::Expired);
        let soon = entry(Some(now + EXPIRING_WITHIN_MS));
        assert_eq!(soon.status(now), EntryStatus::Expiring);
        let later = entry(Some(now + EXPIRING_WITHIN_MS + 1));
        assert_eq!(later.status(now), EntryStatus::Ok);
    }

    #[test]
    fn a_meta_row_round_trips_through_json() {
        let mut meta = entry(Some(99));
        meta.cloud = CloudDelivery::HostBound {
            env: "RENDER_TRANSFER".to_string(),
            hosts: vec!["render.x.io".to_string()],
        };
        meta.last_used_ms = Some(60_000);
        let json = serde_json::to_vec(&meta).unwrap();
        assert_eq!(serde_json::from_slice::<EntryMeta>(&json).unwrap(), meta);
    }

    #[test]
    fn rotation_and_update_keep_what_they_should() {
        let first = entry(None);
        assert_eq!(first.policy, Policy::default_for(&name()));
        let second = first.rotated(&SecretValue::api_key("k"), "ff".repeat(4), 20);
        assert_eq!((second.version, second.kind), (2, SecretKind::ApiKey));
        assert_eq!((second.created_ms, second.rotated_ms), (10, Some(20)));
        let third = second.updated(NewMeta::labelled("main"), 30);
        assert_eq!(third.label, "main");
        assert_eq!(third.policy, second.policy, "no policy given keeps it");
        assert_eq!(third.version, 2);
    }

    #[test]
    fn bad_metadata_is_refused() {
        let long = NewMeta::labelled("x".repeat(MAX_LABEL_CHARS + 1));
        assert!(long.check(&name()).is_err());
        let no_hosts = NewMeta {
            cloud: CloudDelivery::HostBound {
                env: "TOKEN".to_string(),
                hosts: Vec::new(),
            },
            ..NewMeta::default()
        };
        assert!(no_hosts.check(&name()).is_err());
        let bad_env = NewMeta {
            cloud: CloudDelivery::HostBound {
                env: "token-x".to_string(),
                hosts: vec!["h".to_string()],
            },
            ..NewMeta::default()
        };
        assert!(bad_env.check(&name()).is_err());
        assert!(NewMeta::labelled("x".repeat(MAX_LABEL_CHARS))
            .check(&name())
            .is_ok());
    }
}
