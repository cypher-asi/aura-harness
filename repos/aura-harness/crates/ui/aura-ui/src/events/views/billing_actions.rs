//! What the UI asks to change about the signed-in user's subscription,
//! and what came of it (`BillingRequest::Act`, `BillingUpdate::Action`).
//! Nothing here charges money: subscribing and managing open a Stripe
//! page the user confirms in, and cancelling ends the plan with its
//! period; see `docs/billing.md`.

/// A plan z-billing sells through Stripe Checkout.
///
/// Prices and credits copy z-billing-core's constants for display only:
/// Stripe Checkout shows the price that is charged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum PaidPlan {
    /// $20 a month, 5,000 credits
    Pro,
    /// $60 a month, 12,000 credits
    Crusader,
    /// $200 a month, 40,000 credits
    Sage,
}

impl PaidPlan {
    /// Every paid plan, cheapest first.
    pub const ALL: [Self; 3] = [Self::Pro, Self::Crusader, Self::Sage];

    /// z-billing's id of the plan (`pro`).
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Pro => "pro",
            Self::Crusader => "crusader",
            Self::Sage => "sage",
        }
    }

    /// The plan's name as shown (`Pro`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Pro => "Pro",
            Self::Crusader => "Crusader",
            Self::Sage => "Sage",
        }
    }

    /// What it costs a month, in US cents.
    #[must_use]
    pub const fn monthly_price_cents(self) -> i64 {
        match self {
            Self::Pro => 2_000,
            Self::Crusader => 6_000,
            Self::Sage => 20_000,
        }
    }

    /// The credits it grants a month.
    #[must_use]
    pub const fn monthly_credits(self) -> i64 {
        match self {
            Self::Pro => 5_000,
            Self::Crusader => 12_000,
            Self::Sage => 40_000,
        }
    }

    /// The paid plan z-billing calls `id`, if it is one.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|plan| plan.id() == id)
    }
}

/// A change the user asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum BillingAction {
    /// Open Stripe Checkout for the plan in the browser, then watch for
    /// the subscription: answered `Opened`, then `Done`, `NotYet` or
    /// `Failed`
    Subscribe(PaidPlan),
    /// Open the Stripe Customer Portal in the browser: answered `Opened`
    /// or `Failed`
    Manage,
    /// Cancel the subscription at the end of its period, after the user
    /// confirmed, then watch for it: answered `Done`, `NotYet` or
    /// `Failed`
    Cancel,
}

/// What came of a [`BillingAction`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ActionOutcome {
    /// A Stripe page to finish in
    Opened {
        /// The page's `https` link
        url: String,
        /// Whether a browser was started on it; when not, the page shows
        /// the link
        opened: bool,
    },
    /// z-billing shows the change: the page loads again
    Done,
    /// Stripe took it but z-billing did not show it in time
    NotYet,
    /// It failed: why, for the user
    Failed(String),
}

#[cfg(test)]
mod tests {
    use super::PaidPlan;

    #[test]
    fn each_paid_plan_reads_back_from_its_id_and_nothing_else_does() {
        for plan in PaidPlan::ALL {
            assert_eq!(PaidPlan::from_id(plan.id()), Some(plan));
        }
        for id in ["mortal", "free", "Pro", ""] {
            assert_eq!(PaidPlan::from_id(id), None, "{id}");
        }
    }

    #[test]
    fn plans_are_listed_cheapest_first() {
        let prices = PaidPlan::ALL.map(PaidPlan::monthly_price_cents);
        assert!(prices.windows(2).all(|w| w[0] < w[1]), "{prices:?}");
    }
}
