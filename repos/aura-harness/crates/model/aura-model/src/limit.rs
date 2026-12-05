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
    /// Why the account's extra usage (Claude Max "overage") did not
    /// carry the call past the plan's limit, when the provider said.
    pub extra_usage: Option<ExtraUsageRefusal>,
    /// The linked accounts of the plan that reached it, as
    /// [`aura_core_auth::name_accounts`] names them (` (account: …)`),
    /// when the plan's calls tell accounts apart. Written after the
    /// summary, so what reads the reset from it still finds it.
    pub account: Option<String>,
}

/// Why extra usage refused a call the plan's limits refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtraUsageRefusal {
    /// Extra usage is turned off or not set up for the account.
    Off,
    /// Extra usage is on, but its credits ran out.
    OutOfCredits,
    /// Extra usage refused the call without saying why.
    Refused,
}

impl ExtraUsageRefusal {
    /// The refusal a `disabled-reason` names: `out_of_credits` is
    /// [`Self::OutOfCredits`], any other reason (`org_level_disabled`,
    /// `overage_not_provisioned`, ...) [`Self::Off`], none
    /// [`Self::Refused`].
    #[must_use]
    pub fn from_reason(reason: Option<&str>) -> Self {
        match reason.map(str::trim).filter(|reason| !reason.is_empty()) {
            Some("out_of_credits") => Self::OutOfCredits,
            Some(_) => Self::Off,
            None => Self::Refused,
        }
    }

    /// The refusal as the user reads it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "extra usage is off",
            Self::OutOfCredits => "out of extra-usage credits",
            Self::Refused => "extra usage was refused",
        }
    }
}

impl std::fmt::Display for LimitReached {
    /// `Claude plan limit reached (weekly window); out of extra-usage
    /// credits; it resets in 3d 4h.`
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.plan {
            Some(plan) => write!(f, "{} limit reached", plan.label())?,
            None => f.write_str("Usage limit reached")?,
        }
        if let Some(window) = &self.window {
            write!(f, " ({} window)", window_label(window))?;
        }
        if let Some(refusal) = self.extra_usage {
            write!(f, "; {}", refusal.label())?;
        }
        if let Some(wait) = self.wait {
            write!(
                f,
                "; it resets in {}",
                format_duration(wait.as_secs().max(1))
            )?;
        }
        f.write_str(".")?;
        if let Some(account) = &self.account {
            f.write_str(account)?;
        }
        Ok(())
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

/// How long a limit that said nothing of its reset is taken to last.
const UNKNOWN_RESET_SECS: u64 = 15 * 60;

/// The shortest a limit is taken to last, so a reset given as now is not
/// asked for again at once.
const MIN_LIMIT_SECS: u64 = 60;

impl LimitReached {
    /// When the limit resets as of `now` (Unix seconds): its reset time,
    /// else `now` plus its wait, else a quarter hour from `now`; never
    /// sooner than a minute from `now`.
    #[must_use]
    pub fn back_at(&self, now: u64) -> u64 {
        let said = self
            .resets_at
            .or_else(|| self.wait.map(|wait| now.saturating_add(wait.as_secs())))
            .unwrap_or_else(|| now.saturating_add(UNKNOWN_RESET_SECS));
        said.max(now.saturating_add(MIN_LIMIT_SECS))
    }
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
            extra_usage: None,
            account: None,
        }
    }

    #[test]
    fn the_summary_says_why_extra_usage_did_not_cover_it() {
        let out_of_credits = LimitReached {
            extra_usage: Some(ExtraUsageRefusal::OutOfCredits),
            ..limit(Some(Plan::Claude), Some("7d"), Some(3 * 86_400 + 4 * 3600))
        };
        assert_eq!(
            out_of_credits.to_string(),
            "Claude plan limit reached (weekly window); out of extra-usage credits; \
             it resets in 3d 4h."
        );
        let off = LimitReached {
            extra_usage: Some(ExtraUsageRefusal::Off),
            ..limit(Some(Plan::Claude), Some("5h"), None)
        };
        assert_eq!(
            off.to_string(),
            "Claude plan limit reached (5-hour window); extra usage is off."
        );
    }

    #[test]
    fn disabled_reasons_read_as_refusals() {
        let cases = [
            (Some("out_of_credits"), ExtraUsageRefusal::OutOfCredits),
            (Some("org_level_disabled"), ExtraUsageRefusal::Off),
            (Some("overage_not_provisioned"), ExtraUsageRefusal::Off),
            (Some(" "), ExtraUsageRefusal::Refused),
            (None, ExtraUsageRefusal::Refused),
        ];
        for (reason, refusal) in cases {
            assert_eq!(
                ExtraUsageRefusal::from_reason(reason),
                refusal,
                "{reason:?}"
            );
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
