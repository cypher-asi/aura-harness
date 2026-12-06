//! Profile › Billing: the signed-in user's credits, plan and billing
//! period, credit history and payments (`docs/billing.md`). A zui
//! component laid out like a zui-kit folder: its props here, its node
//! tree in `view.rs`, its `billing-*` rules in `style.rs`.
//!
//! ```text
//!  CREDITS
//!    Balance            12,345 credits   $123.45
//!    Used this period   250 credits      since Jun 15, 2025
//!  PLAN
//!    Pro                active
//!    Period             Jun 15 – Jul 15, 2025
//!  HISTORY  2
//!    Jun 20, 2025  usage       claude-sonnet          −250    12,345
//!  PAYMENTS
//!    Jun 15, 2025  $20.00      succeeded              Pro plan
//! ```
//!
//! The host hands every text ready to show ([`BillingSummary`]); the view
//! lays the columns out and cuts what does not fit [`BillingProps::width`].
//! Section headings are zui-kit's [`ListHeading`](zui_kit::ListHeading).
//! The page has three other bodies: loading, signed out and failed. It
//! holds no state; the host scrolls it by rows. Under the plan's facts is
//! an empty, keyed actions row ([`actions_key`]) where subscribing and
//! cancelling will go.

mod style;
mod view;

#[cfg(test)]
mod tests;

pub use style::rules;

use zui::{Component, Cx, Event, Key, Node, ViewCx};

/// Columns a fact's label takes, so the values line up.
pub const LABEL_COLUMNS: usize = 18;

/// Columns a fact's value takes before its detail.
pub const VALUE_COLUMNS: usize = 18;

/// Columns of a history or payment row's date (`Jun 15, 2025`).
pub const DATE_COLUMNS: usize = 12;

/// Columns of a history row's kind tag (`plan grant`, `auto-refill`).
pub const KIND_COLUMNS: usize = 11;

/// Columns of an amount (`+12,345` or `$1,000.00`), right-aligned.
pub const AMOUNT_COLUMNS: usize = 10;

/// What the loading body says.
pub const LOADING: &str = "Loading your billing…";

/// What the signed-out body says.
pub const SIGNED_OUT: &str =
    "Sign in to zOS to see your credits and billing (Profile › Overview › Sign in).";

/// What follows a failure.
pub const RETRY: &str = "Press r to try again.";

/// What History says without any.
pub const NO_HISTORY: &str = "No credit activity yet.";

/// What Payments says without any.
pub const NO_PAYMENTS: &str = "No payments yet.";

/// The colour a value takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    /// The text colour
    #[default]
    Plain,
    /// Muted: less important
    Muted,
    /// The success colour: credits in, active, paid
    Success,
    /// The warning colour: cancelled, running low
    Warning,
    /// The failure colour: past due, failed
    Error,
}

impl Tone {
    /// The variant that gives the tone its colour.
    #[must_use]
    pub const fn variant(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Muted => "muted",
            Self::Success => "success",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

/// A labelled value, with an optional muted detail after it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Fact {
    pub label: String,
    pub value: String,
    pub detail: Option<String>,
    pub tone: Tone,
}

impl Fact {
    /// A plain fact.
    #[must_use]
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            ..Self::default()
        }
    }

    /// `self` with `detail` after its value.
    #[must_use]
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// `self` in `tone`.
    #[must_use]
    pub const fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
}

/// The plan section.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlanCard {
    /// The plan's name (`Pro`, `Mortal (free)`)
    pub name: String,
    /// Its state's word and tone (`active`); `None` without a subscription
    pub state: Option<(String, Tone)>,
    /// Period, renewal, monthly credits, price
    pub facts: Vec<Fact>,
    /// A line under the facts: what having no subscription means
    pub note: Option<String>,
}

/// One credit transaction's row.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HistoryRow {
    pub date: String,
    /// The kind's short word
    pub kind: String,
    pub description: String,
    /// Signed credits (`+5,000`, `−250`)
    pub amount: String,
    /// Whether credits came in, which lights the amount
    pub credit: bool,
    /// The balance after it
    pub balance: String,
}

/// One payment's row.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PaymentRow {
    pub date: String,
    /// The amount with its currency (`$20.00`)
    pub amount: String,
    pub status: String,
    pub status_tone: Tone,
    pub description: String,
}

/// The payments section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaymentsBody {
    /// The payments, newest first; empty when there are none
    Listed(Vec<PaymentRow>),
    /// They could not be read: why, shown muted in the section
    Unavailable(String),
}

/// A loaded page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BillingSummary {
    /// Balance, usage, lifetime totals
    pub credits: Vec<Fact>,
    pub plan: PlanCard,
    /// Newest first
    pub history: Vec<HistoryRow>,
    /// A line under the history when older activity is not shown
    pub history_more: Option<String>,
    pub payments: PaymentsBody,
}

/// What the page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BillingBody {
    /// The first read is on its way
    Loading,
    /// Nobody is signed in to zOS
    SignedOut,
    /// The read failed: why
    Failed(String),
    /// Everything read
    Loaded(Box<BillingSummary>),
}

/// What the billing page shows, and how many columns it has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BillingProps {
    pub body: BillingBody,
    /// The columns the page is laid out in
    pub width: usize,
}

/// The key of the whole page, to find how tall it is laid out.
#[must_use]
pub fn billing_key() -> Key {
    Key::new("billing")
}

/// The key of a section (`credits`, `plan`, `history`, `payments`).
#[must_use]
pub fn section_key(name: &str) -> Key {
    billing_key().child(name)
}

/// The key of the plan's actions row, empty until subscribing and
/// cancelling are added.
#[must_use]
pub fn actions_key() -> Key {
    section_key("plan").child("actions")
}

/// The billing page component.
pub struct Billing;

impl Component for Billing {
    type Props = BillingProps;
    type State = ();
    type Message = ();

    /// Nothing on the page takes the pointer yet.
    fn update(_props: &BillingProps, _state: &mut (), _event: &Event, _cx: &Cx<'_>) -> Option<()> {
        None
    }

    fn view(props: &BillingProps, _state: &(), cx: &ViewCx<'_>) -> Node {
        view::view(props, cx)
    }
}
