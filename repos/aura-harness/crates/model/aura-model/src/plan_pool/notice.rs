//! What the caller is told when a plan call moves to another account.

use aura_core_types::time::format_duration;
use aura_core_types::Plan;
use serde::{Deserialize, Serialize};

use super::AccountStatus;
use crate::window_label;

/// Progress stage the agent loop reports a [`PlanSwitchNotice`] on, with
/// the notice as JSON in its message.
pub const PLAN_SWITCH_STAGE: &str = "plan_switch";

/// [`crate::RetryInfo::reason`] of a call served by another account of
/// its plan.
pub const REASON_SWITCH: &str = "plan_switch";

/// Why a plan call left an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwitchReason {
    /// The account reached a usage limit.
    Limit,
    /// The account is close to a usage limit.
    Near,
    /// The account's sign-in was refused or could not be refreshed.
    SignIn,
}

/// A plan call served by another linked account of the plan than the one
/// it was on: the conversation's own account, or the account the call
/// was first sent to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanSwitchNotice {
    /// The plan.
    pub plan: Plan,
    /// The account left, as the user knows it (its email).
    pub from: String,
    /// The account that served the call.
    pub to: String,
    /// Why `from` was left.
    pub reason: SwitchReason,
    /// The window that ran out or is close to, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    /// When `from`'s limit resets, in Unix seconds, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<u64>,
}

impl PlanSwitchNotice {
    /// The chat's line about it, as of `now` (Unix seconds): `Claude plan
    /// a@x.com reached its weekly limit (it resets in 3d 4h); continuing on
    /// b@x.com.`
    #[must_use]
    pub fn chat_text(&self, now: u64) -> String {
        let window = |what: &str| match &self.window {
            Some(window) => format!("{what} its {} limit", window_label(window)),
            None => format!("{what} its limit"),
        };
        let why = match self.reason {
            SwitchReason::Limit => {
                let resets = self
                    .until
                    .and_then(|until| until.checked_sub(now))
                    .filter(|left| *left > 0)
                    .map(|left| format!(" (it resets in {})", format_duration(left)))
                    .unwrap_or_default();
                format!("{}{resets}", window("reached"))
            }
            SwitchReason::Near => window("is close to"),
            SwitchReason::SignIn => "could not sign in".to_string(),
        };
        format!(
            "{} {} {why}; continuing on {}.",
            self.plan.label(),
            self.from,
            self.to
        )
    }

    /// Whether the account left could not serve the call, rather than
    /// only being close to a limit: worth a warning, not just a note.
    #[must_use]
    pub const fn warns(&self) -> bool {
        !matches!(self.reason, SwitchReason::Near)
    }
}

/// What `status` tells of an account at `now` (Unix seconds), for
/// `whoami`: `weekly limit reached, resets in 3d 4h` for each limit
/// holding, else `5-hour 42% used, weekly 80% used`; `None` when nothing
/// current is known.
#[must_use]
pub fn usage_text(status: &AccountStatus, now: u64) -> Option<String> {
    let limits: Vec<String> = (status.limits.iter())
        .filter(|limit| limit.until > now)
        .map(|limit| {
            let window = limit
                .window
                .as_deref()
                .map_or_else(|| "usage".to_string(), window_label);
            let left = format_duration(limit.until - now);
            format!("{window} limit reached, resets in {left}")
        })
        .collect();
    if !limits.is_empty() {
        return Some(limits.join("; "));
    }
    let used: Vec<String> = (status.windows.iter())
        .filter(|reading| reading.resets_at.is_none_or(|at| at > now))
        .map(|reading| {
            let percent = (reading.used * 100.0).round();
            format!("{} {percent:.0}% used", window_label(&reading.window))
        })
        .collect();
    (!used.is_empty()).then(|| used.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(reason: SwitchReason) -> PlanSwitchNotice {
        PlanSwitchNotice {
            plan: Plan::Claude,
            from: "a@x.com".to_string(),
            to: "b@x.com".to_string(),
            reason,
            window: Some("7d".to_string()),
            until: Some(1_000 + 3 * 86_400 + 4 * 3_600),
        }
    }

    #[test]
    fn the_chat_says_which_account_ran_out_and_which_continues() {
        assert_eq!(
            notice(SwitchReason::Limit).chat_text(1_000),
            "Claude plan a@x.com reached its weekly limit (it resets in 3d 4h); \
             continuing on b@x.com."
        );
        assert_eq!(
            notice(SwitchReason::Near).chat_text(1_000),
            "Claude plan a@x.com is close to its weekly limit; continuing on b@x.com."
        );
        assert_eq!(
            notice(SwitchReason::SignIn).chat_text(1_000),
            "Claude plan a@x.com could not sign in; continuing on b@x.com."
        );
        let unknown = PlanSwitchNotice {
            window: None,
            until: None,
            ..notice(SwitchReason::Limit)
        };
        assert_eq!(
            unknown.chat_text(1_000),
            "Claude plan a@x.com reached its limit; continuing on b@x.com."
        );
    }

    #[test]
    fn the_notice_round_trips_as_json() {
        let sent = notice(SwitchReason::Limit);
        let json = serde_json::to_string(&sent).unwrap();
        assert!(json.contains(r#""reason":"limit""#), "{json}");
        assert_eq!(
            serde_json::from_str::<PlanSwitchNotice>(&json).unwrap(),
            sent
        );
    }

    #[test]
    fn whoami_tells_an_accounts_limits_else_its_use() {
        use super::super::{Limit, WindowReading};
        let reading = |window: &str, used: f64, resets_at: Option<u64>| WindowReading {
            window: window.to_string(),
            used,
            resets_at,
        };
        let mut status = AccountStatus {
            windows: vec![
                reading("5h", 0.42, Some(2_000)),
                reading("7d", 0.8, None),
                reading("7d_opus", 0.9, Some(500)),
            ],
            ..AccountStatus::default()
        };
        assert_eq!(
            usage_text(&status, 1_000).as_deref(),
            Some("5-hour 42% used, weekly 80% used"),
            "the Opus window has reset"
        );
        status.limits.push(Limit {
            window: Some("7d".to_string()),
            until: 1_000 + 2 * 3_600 + 14 * 60,
        });
        assert_eq!(
            usage_text(&status, 1_000).as_deref(),
            Some("weekly limit reached, resets in 2h 14m")
        );
        assert_eq!(usage_text(&AccountStatus::default(), 1_000), None);
    }
}
