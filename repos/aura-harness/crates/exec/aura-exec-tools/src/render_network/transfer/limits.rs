//! How big a transfer may be ([`TransferLimits`], from the integration's
//! settings) and how long its steps may take ([`TransferTimes`]).

use std::time::Duration;

/// Bytes in a GB, as the settings count them.
pub const GB: u64 = 1_000_000_000;

/// Render's own limit on one upload: 100 GB.
pub const RENDER_MAX_UPLOAD_BYTES: u64 = 100 * GB;

/// The size limits, from config (`max_upload_gb`, `max_download_gb`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransferLimits {
    /// Largest archive `upload_scene` sends, in bytes
    pub max_upload_bytes: u64,
    /// Most one `download_outputs` writes, in bytes
    pub max_download_bytes: u64,
}

impl Default for TransferLimits {
    fn default() -> Self {
        Self {
            max_upload_bytes: 10 * GB,
            max_download_bytes: 20 * GB,
        }
    }
}

impl TransferLimits {
    /// The config keys and their labels.
    pub const FIELDS: [(&'static str, &'static str); 2] = [
        (
            "max_upload_gb",
            "Largest scene upload (GB; Render allows 100)",
        ),
        ("max_download_gb", "Most one download may write (GB)"),
    ];

    /// The limits `get` holds by config key; a missing or unreadable
    /// value is its default ([`Self::validate`] says which are wrong).
    #[must_use]
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let defaults = Self::default();
        let read = |key: &str, default: u64| {
            get(key)
                .and_then(|value| gb_to_bytes(&value).ok())
                .unwrap_or(default)
        };
        Self {
            max_upload_bytes: read("max_upload_gb", defaults.max_upload_bytes)
                .min(RENDER_MAX_UPLOAD_BYTES),
            max_download_bytes: read("max_download_gb", defaults.max_download_bytes),
        }
    }

    /// Whether every value `get` holds can be read.
    ///
    /// # Errors
    /// The first one that can't, and why.
    pub fn validate(get: impl Fn(&str) -> Option<String>) -> Result<(), String> {
        for (key, _) in Self::FIELDS {
            if let Some(value) = get(key) {
                gb_to_bytes(&value).map_err(|why| format!("{key} {why}"))?;
            }
        }
        Ok(())
    }

    /// The default of config `key`, as the panel shows it.
    #[must_use]
    pub fn default_of(key: &str) -> Option<String> {
        let defaults = Self::default();
        match key {
            "max_upload_gb" => Some((defaults.max_upload_bytes / GB).to_string()),
            "max_download_gb" => Some((defaults.max_download_bytes / GB).to_string()),
            _ => None,
        }
    }
}

/// `value` GB in bytes.
fn gb_to_bytes(value: &str) -> Result<u64, String> {
    let gb: f64 = value
        .trim()
        .parse()
        .map_err(|_| "must be a number of GB".to_string())?;
    if !gb.is_finite() || gb <= 0.0 || gb > 1_000_000.0 {
        return Err("must be a number of GB above 0".to_string());
    }
    // In range: at most 1e15, which a u64 and an f64 both hold exactly
    // enough for a size limit.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let bytes = (gb * 1e9).round() as u64;
    Ok(bytes)
}

/// How long transfer steps may take. Tests shorten them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransferTimes {
    /// One upload part, sent once
    pub chunk: Duration,
    /// Tries after the first, for a part or a file that failed in a
    /// way worth trying again (5xx, network)
    pub retries: u32,
    /// The wait before the first retry; it doubles each time
    pub backoff: Duration,
    /// One output file, downloaded once
    pub file: Duration,
    /// Longest wait for the next bytes of a download
    pub stall: Duration,
}

impl Default for TransferTimes {
    fn default() -> Self {
        Self {
            chunk: Duration::from_secs(120),
            retries: 3,
            backoff: Duration::from_secs(1),
            file: Duration::from_secs(300),
            stall: Duration::from_secs(300),
        }
    }
}

impl TransferTimes {
    /// The wait before retry `attempt` (from 0): 1, 2, 4 s by default.
    #[must_use]
    pub fn backoff_for(&self, attempt: u32) -> Duration {
        self.backoff.saturating_mul(1u32 << attempt.min(16))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_come_from_config_in_gb() {
        let config = |key: &str| match key {
            "max_upload_gb" => Some("2.5".to_string()),
            "max_download_gb" => Some("500".to_string()),
            _ => None,
        };
        let limits = TransferLimits::from_lookup(config);
        assert_eq!(limits.max_upload_bytes, 2_500_000_000);
        assert_eq!(limits.max_download_bytes, 500 * GB);
        assert!(TransferLimits::validate(config).is_ok());
    }

    #[test]
    fn uploads_never_pass_render_s_100_gb_and_bad_values_are_named() {
        let huge = |_: &str| Some("400".to_string());
        assert_eq!(
            TransferLimits::from_lookup(huge).max_upload_bytes,
            RENDER_MAX_UPLOAD_BYTES
        );
        let bad = |key: &str| (key == "max_download_gb").then(|| "-1".to_string());
        let why = TransferLimits::validate(bad).unwrap_err();
        assert!(why.starts_with("max_download_gb"), "{why}");
        assert_eq!(TransferLimits::from_lookup(bad), TransferLimits::default());
    }

    #[test]
    fn backoff_doubles() {
        let times = TransferTimes::default();
        let waits: Vec<u64> = (0..3).map(|n| times.backoff_for(n).as_secs()).collect();
        assert_eq!(waits, [1, 2, 4]);
    }
}
