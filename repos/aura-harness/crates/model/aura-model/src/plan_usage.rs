//! Reading a plan's usage from the response headers of a call made on it.
//!
//! Two header families are read; anything else, a missing header or a
//! value that does not parse means no reading for that window:
//!
//! - Claude plans (OAuth sign-in): `anthropic-ratelimit-unified-<window>-utilization`
//!   (fraction used, 0 to 1) and `anthropic-ratelimit-unified-<window>-reset`
//!   (Unix seconds), where `<window>` is `5h`, `7d`, `7d_opus`, ... These
//!   are what Claude Code reads; Anthropic does not document them. API-key
//!   headers (`anthropic-ratelimit-tokens-*`, ...) describe per-minute
//!   organization limits, not a plan, and are not read.
//!   Of a refused call, `-status`, `-representative-claim` and `-reset`
//!   say which window ran out, and `-overage-status` (`allowed`,
//!   `allowed_warning`, `rejected`), `-overage-disabled-reason` and
//!   `-overage-reset` whether the account's extra usage (Claude Max
//!   "overage") still serves it.
//! - ChatGPT plans: `x-codex-{primary,secondary}-used-percent` (0 to 100),
//!   `-window-minutes` and `-reset-at` (Unix seconds), or the older
//!   `-reset-after-seconds`, as the Codex CLI reads them.

use crate::ExtraUsageRefusal;
use aura_core_types::{Plan, PlanUsage};
use reqwest::header::HeaderMap;

const UNIFIED_PREFIX: &str = "anthropic-ratelimit-unified-";
const UTILIZATION_SUFFIX: &str = "-utilization";

/// Most windows kept from one response, so a misbehaving upstream can't
/// grow the record.
const MAX_WINDOWS: usize = 8;

/// Every plan window `headers` report, in a stable order. `now_unix` turns
/// a relative reset into a time.
#[must_use]
pub fn from_headers(headers: &HeaderMap, now_unix: u64) -> Vec<PlanUsage> {
    let mut readings = claude(headers);
    readings.extend(chatgpt(headers, now_unix));
    readings.truncate(MAX_WINDOWS);
    readings
}

/// [`from_headers`] at the current time.
#[must_use]
pub fn from_headers_now(headers: &HeaderMap) -> Vec<PlanUsage> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    from_headers(headers, now)
}

fn text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok().map(str::trim)
}

fn fraction(raw: &str) -> Option<f64> {
    raw.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
}

fn unix_seconds(raw: &str) -> Option<u64> {
    raw.parse::<u64>().ok().filter(|v| *v > 0)
}

fn claude(headers: &HeaderMap) -> Vec<PlanUsage> {
    let mut readings: Vec<PlanUsage> = headers
        .keys()
        .filter_map(|name| {
            let window = name
                .as_str()
                .strip_prefix(UNIFIED_PREFIX)?
                .strip_suffix(UTILIZATION_SUFFIX)?;
            let valid = !window.is_empty()
                && window
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_');
            if !valid {
                return None;
            }
            let used = fraction(text(headers, name.as_str())?)?;
            let resets_at =
                text(headers, &format!("{UNIFIED_PREFIX}{window}-reset")).and_then(unix_seconds);
            Some(PlanUsage {
                plan: Plan::Claude,
                account: None,
                window: window.to_string(),
                used,
                resets_at,
            })
        })
        .collect();
    readings.sort_by(|a, b| a.window.cmp(&b.window));
    readings
}

/// What a Claude plan's headers say of a refused call: whether the plan
/// refused it, the window that ran out, when that resets and whether
/// extra usage carries the account past it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClaudeLimit {
    pub(crate) rejected: bool,
    pub(crate) window: Option<String>,
    pub(crate) resets_at: Option<u64>,
    pub(crate) overage: Overage,
}

/// What `-overage-status` says of the account's extra usage (Claude
/// Max "overage"), which may serve calls past the plan's limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Overage {
    /// No overage header, or a status not known here.
    Unknown,
    /// `allowed` or `allowed_warning`: extra usage serves the account,
    /// so a refusal is a short throttle, not a spent plan.
    Allowed,
    /// `rejected`: extra usage did not serve the call either, why
    /// (`-overage-disabled-reason`) and when it resets
    /// (`-overage-reset`).
    Rejected {
        refusal: ExtraUsageRefusal,
        resets_at: Option<u64>,
    },
}

impl ClaudeLimit {
    /// Whether extra usage serves the account past the plan's limits.
    pub(crate) fn on_extra_usage(&self) -> bool {
        self.overage == Overage::Allowed
    }

    /// Why extra usage refused the call, when it did.
    pub(crate) fn extra_usage_refusal(&self) -> Option<ExtraUsageRefusal> {
        match self.overage {
            Overage::Rejected { refusal, .. } => Some(refusal),
            Overage::Unknown | Overage::Allowed => None,
        }
    }

    /// When the account can work again: the window's reset, or extra
    /// usage's when that comes first.
    pub(crate) fn back_at(&self) -> Option<u64> {
        let overage_reset = match self.overage {
            Overage::Rejected { resets_at, .. } => resets_at,
            Overage::Unknown | Overage::Allowed => None,
        };
        match (self.resets_at, overage_reset) {
            (Some(window), Some(overage)) => Some(window.min(overage)),
            (window, overage) => window.or(overage),
        }
    }
}

fn overage(headers: &HeaderMap) -> Overage {
    let unified = |field: &str| text(headers, &format!("{UNIFIED_PREFIX}{field}"));
    match unified("overage-status") {
        Some("allowed" | "allowed_warning") => Overage::Allowed,
        Some("rejected") => Overage::Rejected {
            refusal: ExtraUsageRefusal::from_reason(unified("overage-disabled-reason")),
            resets_at: unified("overage-reset").and_then(unix_seconds),
        },
        _ => Overage::Unknown,
    }
}

/// Most `unified-*` headers [`unified_headers`] lists, and the longest
/// value it keeps, so a misbehaving upstream can't flood the log.
const MAX_LOGGED_HEADERS: usize = 32;
const MAX_LOGGED_VALUE_CHARS: usize = 64;

/// Every `anthropic-ratelimit-unified-*` header as `name=value`, sorted
/// and joined by `, `; empty when there are none. These are rate-limit
/// readings, not credentials, so they are safe to log.
pub(crate) fn unified_headers(headers: &HeaderMap) -> String {
    let mut pairs: Vec<String> = headers
        .iter()
        .filter(|(name, _)| name.as_str().starts_with(UNIFIED_PREFIX))
        .map(|(name, value)| {
            let value = value.to_str().unwrap_or("<non-ascii>").trim();
            let value: String = value.chars().take(MAX_LOGGED_VALUE_CHARS).collect();
            format!("{name}={value}")
        })
        .collect();
    pairs.sort();
    pairs.truncate(MAX_LOGGED_HEADERS);
    pairs.join(", ")
}

/// The Claude plan limit `headers` report; `None` when they carry no
/// plan headers. The window that ran out is the one
/// `-representative-claim` names, else the one whose `-status` is
/// `rejected`, else the most used one at or over its limit.
pub(crate) fn claude_limit(headers: &HeaderMap) -> Option<ClaudeLimit> {
    if !headers
        .keys()
        .any(|name| name.as_str().starts_with(UNIFIED_PREFIX))
    {
        return None;
    }
    let unified = |field: &str| text(headers, &format!("{UNIFIED_PREFIX}{field}"));
    let refused = |window: &str| unified(&format!("{window}-status")) == Some("rejected");
    let readings = claude(headers);
    let window = unified("representative-claim")
        .map(claim_window)
        .or_else(|| {
            let refused_window = readings.iter().find(|r| refused(&r.window));
            refused_window.map(|r| r.window.clone())
        })
        .or_else(|| {
            let over = readings.iter().filter(|r| r.used >= 1.0);
            let most = over.max_by(|a, b| a.used.total_cmp(&b.used));
            most.map(|r| r.window.clone())
        });
    let rejected = unified("status") == Some("rejected") || window.as_deref().is_some_and(refused);
    let resets_at = window
        .as_deref()
        .and_then(|window| unified(&format!("{window}-reset")))
        .and_then(unix_seconds)
        .or_else(|| unified("reset").and_then(unix_seconds));
    Some(ClaudeLimit {
        rejected,
        window,
        resets_at,
        overage: overage(headers),
    })
}

/// A claim as its window's headers name it: `seven_day_opus` → `7d_opus`.
fn claim_window(claim: &str) -> String {
    claim
        .replacen("five_hour", "5h", 1)
        .replacen("seven_day", "7d", 1)
}

fn chatgpt(headers: &HeaderMap, now_unix: u64) -> Vec<PlanUsage> {
    ["primary", "secondary"]
        .into_iter()
        .filter_map(|slot| {
            let header = |field: &str| text(headers, &format!("x-codex-{slot}-{field}"));
            let percent = fraction(header("used-percent")?)?;
            let minutes = header("window-minutes").and_then(|v| v.parse::<u64>().ok());
            let resets_at = header("reset-at").and_then(unix_seconds).or_else(|| {
                header("reset-after-seconds")
                    .and_then(|v| v.parse::<u64>().ok())
                    .map(|after| now_unix.saturating_add(after))
            });
            // Codex treats an all-zero window as no data.
            let has_data = percent > 0.0 || minutes.is_some_and(|m| m > 0) || resets_at.is_some();
            has_data.then(|| PlanUsage {
                plan: Plan::Chatgpt,
                account: None,
                window: minutes
                    .filter(|m| *m > 0)
                    .map_or_else(|| slot.to_string(), window_name),
                used: percent / 100.0,
                resets_at,
            })
        })
        .collect()
}

/// `300` → `5h`, `10080` → `7d`, `90` → `90m`.
#[must_use]
pub fn window_name(minutes: u64) -> String {
    const DAY: u64 = 24 * 60;
    if minutes.is_multiple_of(DAY) {
        format!("{}d", minutes / DAY)
    } else if minutes.is_multiple_of(60) {
        format!("{}h", minutes / 60)
    } else {
        format!("{minutes}m")
    }
}

#[cfg(test)]
mod tests;
