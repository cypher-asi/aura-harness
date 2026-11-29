//! A usage limit that lasts longer than any retry should wait for.

use aura_core_types::time::format_duration;
use aura_core_types::Plan;
use std::time::Duration;

/// A model call refused because a usage limit ran out: a plan's 5-hour
/// or weekly window, or an account's quota. Trying again before it
/// resets only fails again, so the call fails at once, saying when that
/// is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitReached {
    /// The plan whose limit ran out; `None` for an account or a key.
    pub plan: Option<Plan>,
    /// The HTTP status of the refusal.
    pub status: u16,
    /// The window that ran out (`5h`, `7d`, `7d_opus`, ...), when the
    /// provider said.
    pub window: Option<String>,
    /// When the limit resets, in Unix seconds, when the provider said.
    pub resets_at: Option<u64>,
    /// How long until it resets, as of the refusal.
    pub wait: Option<Duration>,
    /// The provider's own words.
    pub message: String,
    /// The provider's id for the refused request.
    pub request_id: Option<String>,
}

impl std::fmt::Display for LimitReached {
    /// `Claude plan limit reached (weekly window); it resets in 3d 4h.`
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.plan {
            Some(plan) => write!(f, "{} limit reached", plan.label())?,
            None => f.write_str("Usage limit reached")?,
        }
        if let Some(window) = &self.window {
            write!(f, " ({} window)", window_label(window))?;
        }
        if let Some(wait) = self.wait {
            write!(
                f,
                "; it resets in {}",
                format_duration(wait.as_secs().max(1))
            )?;
        }
        f.write_str(".")
    }
}

/// A window as the user reads it: `5h` is `5-hour`, `7d` is `weekly`,
/// `7d_opus` is `weekly Opus`; anything else as it is.
#[must_use]
pub fn window_label(window: &str) -> String {
    let (span, model) = window
        .split_once('_')
        .map_or((window, None), |(span, model)| (span, Some(model)));
    let span = match span {
        "5h" => "5-hour",
        "1d" => "daily",
        "7d" => "weekly",
        other => other,
    };
    match model.and_then(capitalized) {
        Some(model) => format!("{span} {model}"),
        None => span.to_string(),
    }
}

fn capitalized(word: &str) -> Option<String> {
    let mut chars = word.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}

/// Seconds since the Unix epoch.
pub(crate) fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limit(plan: Option<Plan>, window: Option<&str>, wait: Option<u64>) -> LimitReached {
        LimitReached {
            plan,
            status: 429,
            window: window.map(str::to_string),
            resets_at: None,
            wait: wait.map(Duration::from_secs),
            message: "rate_limit_error".to_string(),
            request_id: None,
        }
    }

    #[test]
    fn the_summary_names_the_plan_its_window_and_the_reset() {
        let weekly = limit(Some(Plan::Claude), Some("7d"), Some(3 * 86_400 + 4 * 3600));
        assert_eq!(
            weekly.to_string(),
            "Claude plan limit reached (weekly window); it resets in 3d 4h."
        );
        let five_hour = limit(Some(Plan::Chatgpt), Some("5h"), Some(2 * 3600 + 14 * 60));
        assert_eq!(
            five_hour.to_string(),
            "ChatGPT plan limit reached (5-hour window); it resets in 2h 14m."
        );
        assert_eq!(
            limit(None, None, Some(7200)).to_string(),
            "Usage limit reached; it resets in 2h 0m."
        );
        assert_eq!(
            limit(Some(Plan::Claude), None, None).to_string(),
            "Claude plan limit reached."
        );
    }

    #[test]
    fn windows_read_as_words() {
        assert_eq!(window_label("5h"), "5-hour");
        assert_eq!(window_label("7d"), "weekly");
        assert_eq!(window_label("7d_opus"), "weekly Opus");
        assert_eq!(window_label("7d_sonnet"), "weekly Sonnet");
        assert_eq!(window_label("90m"), "90m");
        assert_eq!(window_label("primary"), "primary");
    }
}
