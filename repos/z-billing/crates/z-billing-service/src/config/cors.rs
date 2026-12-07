//! `CORS_ORIGINS`: the browser origins allowed to call the API.
//!
//! The setting is a comma-separated list of `http(s)://host[:port]`
//! origins. Each entry is trimmed, lower-cased and stripped of a trailing
//! `/`, so `https://App.zero.tech/` matches the `Origin` a browser sends
//! (`https://app.zero.tech`). An entry that isn't an origin is ignored
//! with a startup warning.
//!
//! Without the setting the service keeps its old behaviour, mirroring any
//! origin with credentials, and warns at startup: the live service keeps
//! working until its real list is set.

use axum::http::HeaderValue;

/// The allowed CORS origins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum CorsOrigins {
    /// `CORS_ORIGINS` is missing: any origin is allowed (mirrored, with
    /// credentials), as before the setting was validated.
    #[default]
    Unset,
    /// `*`: any origin is allowed, on purpose.
    Any,
    /// Only these origins are allowed.
    List {
        /// The origins, as a browser sends them.
        allowed: Vec<HeaderValue>,
        /// Entries that weren't origins, as written.
        ignored: Vec<String>,
    },
}

impl CorsOrigins {
    /// Parse the `CORS_ORIGINS` value; `None` or blank is [`Self::Unset`].
    /// A `*` entry anywhere allows any origin.
    #[must_use]
    pub fn parse(raw: Option<&str>) -> Self {
        let Some(raw) = raw.filter(|r| !r.trim().is_empty()) else {
            return Self::Unset;
        };
        let entries: Vec<&str> = raw
            .split(',')
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .collect();
        if entries.contains(&"*") {
            return Self::Any;
        }
        let mut allowed = Vec::new();
        let mut ignored = Vec::new();
        for entry in entries {
            match origin(entry) {
                Some(value) => allowed.push(value),
                None => ignored.push(entry.to_string()),
            }
        }
        Self::List { allowed, ignored }
    }

    /// What to warn about at startup: a missing or `*` setting, ignored
    /// entries, or a list that allows nothing.
    #[must_use]
    pub fn warnings(&self) -> Vec<String> {
        match self {
            Self::Unset => vec![
                "CORS_ORIGINS is not set: any origin may call the API with credentials. \
                 Set it to the allowed origins, comma-separated."
                    .to_string(),
            ],
            Self::Any => vec![
                "CORS_ORIGINS is `*`: any origin may call the API with credentials.".to_string(),
            ],
            Self::List { allowed, ignored } => {
                let mut warnings: Vec<String> = ignored
                    .iter()
                    .map(|e| format!("CORS_ORIGINS entry `{e}` is not an http(s) origin; ignored"))
                    .collect();
                if allowed.is_empty() {
                    warnings.push(
                        "CORS_ORIGINS allows no origin: browsers can't call the API.".to_string(),
                    );
                }
                warnings
            }
        }
    }
}

/// `entry` as the `Origin` value a browser sends, when it is an
/// `http(s)://host[:port]` origin (a trailing `/` is dropped).
fn origin(entry: &str) -> Option<HeaderValue> {
    let entry = entry
        .strip_suffix('/')
        .unwrap_or(entry)
        .to_ascii_lowercase();
    let host = entry
        .strip_prefix("https://")
        .or_else(|| entry.strip_prefix("http://"))?;
    let is_host_char = |c: char| c.is_ascii_alphanumeric() || "-.:[]".contains(c);
    if host.is_empty() || !host.chars().all(is_host_char) {
        return None;
    }
    HeaderValue::from_str(&entry).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(allowed: &[&str], ignored: &[&str]) -> CorsOrigins {
        CorsOrigins::List {
            allowed: allowed
                .iter()
                .map(|o| HeaderValue::from_str(o).unwrap())
                .collect(),
            ignored: ignored.iter().map(ToString::to_string).collect(),
        }
    }

    #[test]
    fn parses_the_setting() {
        let cases = [
            (None, CorsOrigins::Unset),
            (Some("  "), CorsOrigins::Unset),
            (Some("*"), CorsOrigins::Any),
            (Some("https://a.example, *"), CorsOrigins::Any),
            (
                Some(" https://App.Example/ ,http://localhost:3000,,"),
                list(&["https://app.example", "http://localhost:3000"], &[]),
            ),
            (
                Some("app.example, https://a.example/path, ftp://x, https://"),
                list(
                    &[],
                    &[
                        "app.example",
                        "https://a.example/path",
                        "ftp://x",
                        "https://",
                    ],
                ),
            ),
        ];
        for (raw, expected) in cases {
            assert_eq!(CorsOrigins::parse(raw), expected, "{raw:?}");
        }
    }

    #[test]
    fn warns_about_open_or_broken_settings() {
        let count = |raw| CorsOrigins::parse(raw).warnings().len();
        assert_eq!(count(None), 1);
        assert_eq!(count(Some("*")), 1);
        assert_eq!(count(Some("https://a.example")), 0);
        assert_eq!(count(Some("https://a.example, nope")), 1);
        // Two ignored entries, and nothing allowed.
        assert_eq!(count(Some("nope, nada")), 3);
    }
}
