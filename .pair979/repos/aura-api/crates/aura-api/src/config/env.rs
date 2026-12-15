//! Reading single variables: trimmed text, whole numbers in range, URLs.

use super::ConfigError;
use std::time::Duration;

/// The environment, as a lookup by name (the process env, or a map in
/// tests). Blank values count as unset.
pub(super) struct Env<F> {
    lookup: F,
}

impl<F: Fn(&str) -> Option<String>> Env<F> {
    pub(super) const fn new(lookup: F) -> Self {
        Self { lookup }
    }

    /// The trimmed value of `var`, or `None` when it is unset or blank.
    pub(super) fn text(&self, var: &str) -> Option<String> {
        (self.lookup)(var)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    }

    /// Whole seconds in `min..=max`, `default` when unset.
    pub(super) fn secs(
        &self,
        var: &'static str,
        default: u64,
        min: u64,
        max: u64,
    ) -> Result<Duration, ConfigError> {
        let Some(raw) = self.text(var) else {
            return Ok(Duration::from_secs(default));
        };
        match raw.parse::<u64>() {
            Ok(secs) if (min..=max).contains(&secs) => Ok(Duration::from_secs(secs)),
            _ => Err(ConfigError::Invalid {
                var,
                why: format!("must be a whole number of seconds from {min} to {max}"),
            }),
        }
    }
}

/// The origin of an HTTPS URL (loopback `http` is allowed, for local
/// development), with no user, password, path, query or fragment: the
/// form `scheme://host[:port]`.
pub(super) fn origin(var: &'static str, raw: &str) -> Result<String, ConfigError> {
    let invalid = |why: &str| ConfigError::Invalid {
        var,
        why: why.to_string(),
    };
    let url = reqwest::Url::parse(raw).map_err(|_| invalid("must be a URL"))?;
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if !(url.scheme() == "https" || (loopback && url.scheme() == "http")) {
        return Err(invalid("must be https (http only for localhost)"));
    }
    if url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        return Err(invalid(
            "must be an origin only: scheme, host and port, no path or credentials",
        ));
    }
    Ok(url.origin().ascii_serialization())
}
