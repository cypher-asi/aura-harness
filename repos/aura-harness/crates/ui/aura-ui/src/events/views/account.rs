//! The signed-in ZID account and the linked plans, for Profile.

/// Who is signed in to ZID and since when. It never holds a token or any
/// other secret: only what Profile shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ZidAccountView {
    /// The email signed in with
    pub email: String,
    /// ZID identity id
    pub identity_id: String,
    /// When the session was made at sign-in, in Unix milliseconds
    pub signed_in_at_ms: i64,
}

/// Latest provider quota readings, keyed by the local link, without credentials.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PlanUsageView {
    pub link_id: String,
    /// Account the plan pool selects for the current conversation and model.
    pub selected: bool,
    /// Last account observation in Unix seconds.
    pub seen_at: u64,
    pub windows: Vec<UsageWindowView>,
}

/// One subscription window. Overages may exceed 100%.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct UsageWindowView {
    pub window: String,
    pub percent: u32,
    pub resets_at: Option<u64>,
    /// Whether this window limits the current model.
    pub applies: bool,
}

/// One linked subscription plan, as Profile lists it. It never holds a
/// token: only the token's last characters, which are kept for this.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LinkedPlanView {
    /// The link's local id, stable while it stays linked
    pub id: String,
    /// Provider id as `/login` takes it (`claude`, `chatgpt`,
    /// `openrouter`)
    pub provider_id: String,
    /// Provider name (`Claude`)
    pub provider: String,
    /// The account's email or other label; `None` when the provider gave
    /// none
    pub email: Option<String>,
    /// Plan tier the provider reported (`Max 20x`, `Plus`); `None` when
    /// unknown
    pub tier: Option<String>,
    /// The access token's last characters; `None` for plans linked
    /// before they were kept
    pub token_tail: Option<String>,
    /// When the plan was linked, in Unix milliseconds
    pub linked_at_ms: i64,
    /// Whether it can serve requests
    pub status: LinkedPlanStatus,
}

impl LinkedPlanView {
    /// Provider and tier, e.g. `Claude Max 20x`, or the provider alone
    /// when the tier is unknown.
    #[must_use]
    pub fn name(&self) -> String {
        match &self.tier {
            Some(tier) => format!("{} {tier}", self.provider),
            None => self.provider.clone(),
        }
    }
}

/// Whether a linked plan can serve requests.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LinkedPlanStatus {
    /// Signed in and usable
    #[default]
    Active,
    /// Signed in, but the account's plan is not enabled for this app
    PlanDisabled,
    /// The sign-in was revoked or expired; `reason` says why
    NeedsSignIn {
        /// Safe, user-facing reason
        reason: String,
    },
}

/// How many characters of a token [`masked_token`] shows.
const SHOWN_CHARS: usize = 4;

/// `tail` behind a mask, as a page shows a token: `••••abcd`. At most the
/// last four characters of `tail` are shown, whatever it is given.
#[must_use]
pub fn masked_token(tail: &str) -> String {
    let count = tail.chars().count();
    let shown: String = tail
        .chars()
        .skip(count.saturating_sub(SHOWN_CHARS))
        .collect();
    format!("••••{shown}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_masked_token_shows_only_its_last_four_characters() {
        assert_eq!(masked_token("abcd"), "••••abcd");
        assert_eq!(masked_token("sk-ant-oat01-secret-wxyz"), "••••wxyz");
        assert_eq!(masked_token("xy"), "••••xy");
    }

    #[test]
    fn a_plan_is_named_by_its_provider_and_tier() {
        let mut plan = LinkedPlanView {
            provider: "Claude".into(),
            ..LinkedPlanView::default()
        };
        assert_eq!(plan.name(), "Claude");
        plan.tier = Some("Max 20x".into());
        assert_eq!(plan.name(), "Claude Max 20x");
    }
}
