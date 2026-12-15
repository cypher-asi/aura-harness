//! The opt-in fallback for a Claude plan that hit its limit: retry the
//! call once on the model's aura-gateway twin (`claude/X` → `aura-X`),
//! billed to the zOS account, and keep using the twin until the plan's
//! limit resets.
//!
//! The choice is `AURA_PLAN_LIMIT_FALLBACK=zos` (off by default), or an
//! agent's own through [`crate::ModelRequest::plan_limit_fallback`]. The
//! fallback is never used without a zOS sign-in: the request must carry
//! the zOS JWT the router bills to. [`crate::RoutedProvider`] applies it
//! and tells the caller with a [`PlanFallbackNotice`] through
//! [`crate::emit_retry`].
//!
//! A call the twin served is recorded under the twin's id as its route,
//! so it is priced at the model's list price like any aura-gateway call
//! and counted as zOS usage, not the Claude plan's.

use crate::model_catalog::CLAUDE_PREFIX;
use aura_core_types::time::format_duration;
use serde::{Deserialize, Serialize};
use tracing::warn;

/// Environment variable naming the default fallback.
pub const ENV_PLAN_LIMIT_FALLBACK: &str = "AURA_PLAN_LIMIT_FALLBACK";

/// Progress stage the agent loop reports a [`PlanFallbackNotice`] on,
/// with the notice as JSON in its message.
pub const PLAN_FALLBACK_STAGE: &str = "plan_limit_fallback";

/// [`crate::RetryInfo::reason`] of a call served by the twin.
pub const REASON_FALLBACK: &str = "plan_limit_fallback";

/// [`crate::RetryInfo::reason`] of the first plan call after the reset.
pub const REASON_RESTORED: &str = "plan_limit_restored";

/// What an agent's row says while its calls run on the twin.
pub const ROW_TEXT: &str = "Claude plan limit reached; continuing on zOS credits";

/// Where a `claude/*` call goes once its plan's limit is reached.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlanLimitFallback {
    /// Nowhere: the call fails with the limit, as without this setting.
    #[default]
    Off,
    /// The model's aura-gateway twin, billed to the zOS account.
    Zos,
}

impl PlanLimitFallback {
    /// `zos`, or `off` / `none` (any case); `None` for anything else.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "zos" => Some(Self::Zos),
            "off" | "none" | "" => Some(Self::Off),
            _ => None,
        }
    }

    /// The setting's word, as [`Self::parse`] reads it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Zos => "zos",
        }
    }

    /// The default from [`ENV_PLAN_LIMIT_FALLBACK`] as `lookup` reads it.
    /// An unknown value is logged and means [`Self::Off`].
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        let Some(value) = lookup(ENV_PLAN_LIMIT_FALLBACK) else {
            return Self::Off;
        };
        Self::parse(&value).unwrap_or_else(|| {
            warn!(
                value = %value,
                "{ENV_PLAN_LIMIT_FALLBACK} is neither `zos` nor `off`; the plan-limit fallback is off"
            );
            Self::Off
        })
    }

    /// The default from the environment.
    #[must_use]
    pub fn from_env() -> Self {
        Self::from_lookup(|name| std::env::var(name).ok())
    }
}

/// The aura-gateway twin of `model`: `aura-X` for `claude/X`; `None` for
/// any other route.
#[must_use]
pub fn router_twin(model: &str) -> Option<String> {
    let name = model.strip_prefix(CLAUDE_PREFIX)?.trim();
    (!name.is_empty()).then(|| format!("aura-{name}"))
}

/// A `claude/*` call served by its twin because the plan's limit was
/// reached, or (`restored`) the first one back on the plan after it reset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanFallbackNotice {
    /// The model the call asked for (`claude/claude-opus-4-7`).
    pub model: String,
    /// Its twin that served it (`aura-claude-opus-4-7`).
    pub twin: String,
    /// When the plan's limit resets and calls go back to it, in Unix
    /// seconds.
    pub until: u64,
    /// Whether this call went back to the plan.
    #[serde(default)]
    pub restored: bool,
}

impl PlanFallbackNotice {
    /// The chat's line about it, as of `now` (Unix seconds).
    #[must_use]
    pub fn chat_text(&self, now: u64) -> String {
        if self.restored {
            return "Claude plan limit reset; back on the Claude plan.".to_string();
        }
        let resets = match self.until.checked_sub(now).filter(|left| *left > 0) {
            Some(left) => format!("it resets in {}", format_duration(left)),
            None => "it resets soon".to_string(),
        };
        format!(
            "{ROW_TEXT} ({}) until the plan resets; {resets}.",
            self.twin
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_reads_zos_or_off() {
        assert_eq!(
            PlanLimitFallback::parse("ZOS"),
            Some(PlanLimitFallback::Zos)
        );
        assert_eq!(
            PlanLimitFallback::parse(" off "),
            Some(PlanLimitFallback::Off)
        );
        assert_eq!(
            PlanLimitFallback::parse("none"),
            Some(PlanLimitFallback::Off)
        );
        assert_eq!(PlanLimitFallback::parse("router"), None);
        let env = |value: &'static str| move |_: &str| Some(value.to_string());
        assert_eq!(
            PlanLimitFallback::from_lookup(env("zos")),
            PlanLimitFallback::Zos
        );
        assert_eq!(
            PlanLimitFallback::from_lookup(env("maybe")),
            PlanLimitFallback::Off
        );
        assert_eq!(
            PlanLimitFallback::from_lookup(|_| None),
            PlanLimitFallback::Off
        );
    }

    #[test]
    fn only_claude_plan_models_have_a_twin() {
        assert_eq!(
            router_twin("claude/claude-opus-4-7").as_deref(),
            Some("aura-claude-opus-4-7")
        );
        assert_eq!(router_twin("aura-claude-opus-4-7"), None);
        assert_eq!(router_twin("chatgpt/gpt-5.4"), None);
        assert_eq!(router_twin("claude/"), None);
    }

    #[test]
    fn the_chat_says_where_calls_go_and_until_when() {
        let notice = PlanFallbackNotice {
            model: "claude/claude-opus-4-7".to_string(),
            twin: "aura-claude-opus-4-7".to_string(),
            until: 1_000 + 2 * 3600,
            restored: false,
        };
        assert_eq!(
            notice.chat_text(1_000),
            "Claude plan limit reached; continuing on zOS credits (aura-claude-opus-4-7) \
             until the plan resets; it resets in 2h 0m."
        );
        let back = PlanFallbackNotice {
            restored: true,
            ..notice
        };
        assert_eq!(
            back.chat_text(1_000),
            "Claude plan limit reset; back on the Claude plan."
        );
    }
}
