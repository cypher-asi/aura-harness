//! What the UI and the session say about Profile › Billing: one type each
//! way, carried by `UiEvent::Billing` and `UiCommand::Billing`. The
//! session reads z-billing through the gateway and hands the page a
//! [`BillingSnapshot`], already mapped from z-billing's JSON; see
//! `docs/billing.md`.
//!
//! Credits are z-billing's cents: one credit is one cent of a US dollar.

/// Nonsecret identity attached to a billing request. The session echoes the
/// generation on every reply and checks the account before changing a plan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BillingScope {
    /// Advances whenever the UI changes identity, including a return to a previous account.
    pub generation: u64,
    /// Displayed sign-in (also distinguishes environment-token sign-ins).
    pub user: Option<String>,
    /// Stored session's user id and sign-in time, if available.
    pub session: Option<(String, i64)>,
}

/// A request of the UI about billing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BillingRequest {
    /// Read the account, the subscription, the credit history and the
    /// payments: answered by [`BillingUpdate::Loaded`], `SignedOut` or
    /// `Failed`
    Load,
    /// Change the subscription: answered by [`BillingUpdate::Action`]
    /// (`docs/billing.md`, Subscribing and cancelling)
    Act(super::billing_actions::BillingAction),
}

/// The session's word to the UI about billing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BillingUpdate {
    /// Everything read
    Loaded(Box<BillingSnapshot>),
    /// Nobody is signed in to zOS, so there is no billing account to read
    SignedOut,
    /// The account or the subscription could not be read
    Failed {
        /// Why, for the user
        message: String,
    },
    /// What came of a [`BillingRequest::Act`]
    Action {
        /// What was asked
        action: super::billing_actions::BillingAction,
        /// What came of it
        outcome: super::billing_actions::ActionOutcome,
    },
}

/// The signed-in user's billing as the page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BillingSnapshot {
    /// Balance and lifetime totals
    pub credits: CreditsView,
    /// The plan and its billing period
    pub subscription: SubscriptionView,
    /// Credits used in the current period, when the loaded history
    /// reaches back to its start
    pub usage: Option<UsageView>,
    /// Credit history, newest first
    pub transactions: Vec<CreditTransactionView>,
    /// Whether older transactions exist than those loaded
    pub transactions_more: bool,
    /// Card payments, or why they could not be read
    pub payments: PaymentsView,
}

/// The account's credits.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CreditsView {
    /// What can be spent now
    pub balance_cents: i64,
    /// Bought, ever
    pub lifetime_purchased_cents: i64,
    /// Granted by plans, sign-up, daily grants and bonuses, ever
    pub lifetime_granted_cents: i64,
    /// Spent, ever
    pub lifetime_used_cents: i64,
    /// Whether credits are bought on their own when the balance runs low
    pub auto_refill: bool,
}

/// Credits used since `since_ms`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsageView {
    /// Where the window starts, in Unix milliseconds
    pub since_ms: i64,
    /// Credits used since then (a positive number)
    pub used_cents: i64,
    /// What the window is
    pub window: UsageWindow,
}

/// The window usage is summed over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageWindow {
    /// The subscription's current billing period
    Period,
    /// The last 30 days, for the free plan, which has no period
    Last30Days,
}

/// The plan and its billing period.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubscriptionView {
    /// z-billing's plan id: `mortal` (free), `pro`, `crusader`, `sage`
    pub plan: String,
    /// The subscription's state; `None` without a paid subscription
    pub state: Option<SubscriptionState>,
    /// Credits the plan grants each month
    pub monthly_credits: i64,
    /// What the plan costs each month, in cents; `None` from a z-billing
    /// that does not say
    pub monthly_price_cents: Option<i64>,
    /// Start of the current billing period, in Unix milliseconds
    pub period_start_ms: Option<i64>,
    /// End of the current billing period (the renewal), in Unix
    /// milliseconds
    pub period_end_ms: Option<i64>,
}

impl SubscriptionView {
    /// Whether there is a paid subscription, in any state.
    #[must_use]
    pub const fn is_subscribed(&self) -> bool {
        self.state.is_some()
    }
}

/// Where a paid subscription stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubscriptionState {
    /// Paid up; renews at the period's end
    Active,
    /// Cancelled: it stays on until the period's end, then does not renew
    Cancelled,
    /// A payment failed
    PastDue,
    /// A state this build does not know, as z-billing named it
    Other(String),
}

/// What moved credits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreditKind {
    /// Bought
    Purchase,
    /// Spent on models, compute or tools
    Usage,
    /// A plan's monthly grant
    SubscriptionGrant,
    /// The monthly allowance (a plan's, or the free plan's)
    MonthlyAllowance,
    /// Given back
    Refund,
    /// A promotion
    Bonus,
    /// Bought on their own when the balance ran low
    AutoRefill,
    /// The one-time sign-up grant
    SignupGrant,
    /// The daily grant
    DailyGrant,
    /// A referral bonus
    ReferralBonus,
    /// A kind this build does not know, as z-billing named it
    Other(String),
}

/// One credit transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreditTransactionView {
    /// z-billing's id
    pub id: String,
    /// What moved the credits
    pub kind: CreditKind,
    /// Credits in (positive) or out (negative)
    pub amount_cents: i64,
    /// The balance after it
    pub balance_after_cents: i64,
    /// What z-billing says about it
    pub description: String,
    /// When, in Unix milliseconds; `None` when z-billing's time did not
    /// read
    pub at_ms: Option<i64>,
}

/// The card payments, or why they could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaymentsView {
    /// The payments, newest first; empty when there are none
    Listed {
        /// The payments
        payments: Vec<PaymentView>,
        /// Whether older payments exist than those listed
        more: bool,
    },
    /// They could not be read, for this reason; the rest of the page
    /// still shows
    Unavailable(String),
}

/// One card payment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentView {
    /// Stripe's id
    pub id: String,
    /// In the currency's smallest unit
    pub amount_cents: i64,
    /// ISO currency code, lower case (`usd`)
    pub currency: String,
    /// Stripe's status (`succeeded`, `processing`, ...)
    pub status: String,
    /// What it paid for
    pub description: Option<String>,
    /// When, in Unix milliseconds
    pub at_ms: Option<i64>,
}
