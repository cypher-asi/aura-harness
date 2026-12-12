//! `SERVICE_API_KEYS`: one key per calling service, each limited to the
//! routes that service needs.
//!
//! The setting is a comma-separated list of `service:scopes=key` entries,
//! such as `aura-gateway:usage=k1,aura-network:grants=k2`. `scopes` is
//! `usage` (the `/v1/usage*` routes), `grants` (the signup, daily and
//! referral grants) or both joined with `+`. A request with one of these
//! keys acts as its service, whatever `X-Service-Name` says, and gets 403
//! on a route outside its scopes. An entry that doesn't parse is ignored
//! with a startup warning that names its service, never its key.
//!
//! `SERVICE_API_KEY`, the single shared key, still opens every service
//! route and takes its name from `X-Service-Name`; the service warns at
//! startup while it is set.

use crate::crypto::constant_time_eq;

/// A group of service routes a key may call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceScope {
    /// `/v1/usage`, `/batch`, `/quote` and `/check`.
    Usage,
    /// `/v1/credits/signup-grant`, `/daily-grant` and `/referral-grant`.
    Grants,
}

/// The scopes a key holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServiceScopes {
    /// May call the usage routes.
    pub usage: bool,
    /// May call the grant routes.
    pub grants: bool,
}

impl ServiceScopes {
    /// Every scope: the shared `SERVICE_API_KEY`.
    pub const ALL: Self = Self {
        usage: true,
        grants: true,
    };

    /// Whether these scopes include `scope`.
    #[must_use]
    pub fn allows(self, scope: ServiceScope) -> bool {
        match scope {
            ServiceScope::Usage => self.usage,
            ServiceScope::Grants => self.grants,
        }
    }

    /// Parse `usage`, `grants` or `usage+grants`.
    fn parse(raw: &str) -> Option<Self> {
        let mut scopes = Self {
            usage: false,
            grants: false,
        };
        for scope in raw.split('+').map(str::trim) {
            match scope {
                "usage" => scopes.usage = true,
                "grants" => scopes.grants = true,
                _ => return None,
            }
        }
        Some(scopes)
    }
}

/// One service's key.
#[derive(Clone, PartialEq, Eq)]
pub struct ServiceKey {
    /// The service the key belongs to; requests with it act as this.
    pub service: String,
    /// What the key may call.
    pub scopes: ServiceScopes,
    key: String,
}

impl std::fmt::Debug for ServiceKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServiceKey")
            .field("service", &self.service)
            .field("scopes", &self.scopes)
            .field("key", &"<set>")
            .finish()
    }
}

/// The parsed `SERVICE_API_KEYS`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServiceKeys {
    /// The usable keys.
    pub keys: Vec<ServiceKey>,
    /// Why each ignored entry was ignored, without its key.
    pub ignored: Vec<String>,
}

impl ServiceKeys {
    /// Parse the `SERVICE_API_KEYS` value; `None` or blank has no keys.
    #[must_use]
    pub fn parse(raw: Option<&str>) -> Self {
        let mut parsed = Self::default();
        let entries = raw.unwrap_or("").split(',').map(str::trim);
        for (index, entry) in entries.filter(|e| !e.is_empty()).enumerate() {
            match key_entry(entry) {
                Ok(key) if parsed.keys.iter().any(|k| k.key == key.key) => {
                    let service = key.service;
                    let why = format!(
                        "entry {} ({service}) repeats another entry's key",
                        index + 1
                    );
                    parsed.ignored.push(why);
                }
                Ok(key) => parsed.keys.push(key),
                Err(why) => parsed.ignored.push(format!("entry {}: {why}", index + 1)),
            }
        }
        parsed
    }

    /// The key equal to `given`, compared in constant time against every
    /// key.
    #[must_use]
    pub fn find(&self, given: &str) -> Option<&ServiceKey> {
        let mut found = None;
        for key in &self.keys {
            if constant_time_eq(given, &key.key) && found.is_none() {
                found = Some(key);
            }
        }
        found
    }

    /// What to warn about at startup: ignored entries, and the shared key
    /// while `legacy_key_set`.
    #[must_use]
    pub fn warnings(&self, legacy_key_set: bool) -> Vec<String> {
        let mut warnings: Vec<String> = self
            .ignored
            .iter()
            .map(|why| format!("SERVICE_API_KEYS {why}; ignored"))
            .collect();
        if legacy_key_set {
            warnings.push(
                "SERVICE_API_KEY is set: anyone holding it can call every service route as any \
                 service. Give each service its own key in SERVICE_API_KEYS and unset it."
                    .to_string(),
            );
        }
        warnings
    }
}

/// Parse one `service:scopes=key` entry.
fn key_entry(entry: &str) -> Result<ServiceKey, &'static str> {
    let (name, key) = entry.split_once('=').ok_or("has no `=key`")?;
    let (service, scopes) = name
        .split_once(':')
        .ok_or("has no `:scopes` (usage, grants or usage+grants)")?;
    let service = service.trim();
    let is_name_char = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    if service.is_empty() || !service.chars().all(is_name_char) {
        return Err("has an invalid service name");
    }
    let scopes = ServiceScopes::parse(scopes).ok_or("has an unknown scope")?;
    let key = key.trim();
    if key.is_empty() {
        return Err("has an empty key");
    }
    Ok(ServiceKey {
        service: service.to_string(),
        scopes,
        key: key.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const USAGE: ServiceScopes = ServiceScopes {
        usage: true,
        grants: false,
    };

    #[test]
    fn parses_the_setting() {
        let keys = ServiceKeys::parse(Some(
            " aura-gateway:usage=k1== , aura-network:grants+usage=k2,,",
        ));
        assert!(keys.ignored.is_empty(), "{:?}", keys.ignored);
        assert_eq!(keys.keys.len(), 2);
        let gateway = keys.find("k1==").unwrap();
        assert_eq!(gateway.service, "aura-gateway");
        assert_eq!(gateway.scopes, USAGE);
        let network = keys.find("k2").unwrap();
        assert_eq!(network.service, "aura-network");
        assert_eq!(network.scopes, ServiceScopes::ALL);
        assert!(keys.find("k1").is_none());
        assert!(keys.find("").is_none());
        assert_eq!(ServiceKeys::parse(None), ServiceKeys::default());
    }

    #[test]
    fn ignores_bad_entries_without_printing_their_keys() {
        let raw = "nokey, a=secret1, b:admin=secret2, :usage=secret3, c d:usage=secret4, \
                   e:usage=, f:usage=dup, g:grants=dup";
        let keys = ServiceKeys::parse(Some(raw));
        assert_eq!(keys.keys.len(), 1);
        assert_eq!(keys.keys[0].service, "f");
        assert_eq!(keys.ignored.len(), 7);
        let warnings = keys.warnings(false).join("\n");
        for secret in ["secret1", "secret2", "secret3", "secret4", "dup"] {
            assert!(!warnings.contains(secret), "{secret} in {warnings}");
        }
        assert!(!format!("{keys:?}").contains("dup"));
    }

    #[test]
    fn warns_while_the_shared_key_is_set() {
        let keys = ServiceKeys::parse(Some("a:usage=k"));
        assert_eq!(keys.warnings(false), Vec::<String>::new());
        assert_eq!(keys.warnings(true).len(), 1);
    }

    #[test]
    fn scopes_allow_only_their_routes() {
        assert!(USAGE.allows(ServiceScope::Usage));
        assert!(!USAGE.allows(ServiceScope::Grants));
        assert!(ServiceScopes::ALL.allows(ServiceScope::Grants));
    }
}
