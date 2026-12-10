//! Profile › Billing: the signed-in user's credits, plan and billing
//! period, credit history and payments (`docs/billing.md`). A zui
//! component laid out like a zui kit folder: its props here, its node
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
//! Section headings are zui's kit [`ListHeading`](zui::kit::ListHeading).
//! The page has three other bodies: loading, signed out and failed. It
//! holds no state; the host scrolls it by rows.
//!
//! Under the plan's facts are its actions ([`PlanActions`], keyed
//! [`actions_key`]): a row per paid plan offered to a free account, each
//! with a Subscribe button, then a question, a row of buttons and a toned
//! status line, each there only when the host gives it. Buttons are
//! zui kit [`Button`](zui::kit::Button)s numbered offers first, keyed
//! [`action_key`]; a press on an enabled one is
//! [`BillingMessage::Pressed`].
//!
//! ```text
//!  PLAN
//!    Mortal (free)
//!    No subscription: free plan, 2,500 credits each month.
//!    Pro                $20 a month        5,000 credits    Subscribe
//!    Crusader           $60 a month        12,000 credits   Subscribe
//! ```

mod actions;
mod style;
mod view;

#[cfg(test)]
mod action_tests;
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
    "Sign in to zID to see your credits and billing (Profile › Overview › Sign in).";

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
    /// What can be done about the plan, under the note
    pub actions: PlanActions,
}

/// A button of the plan's actions.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ActionButton {
    pub label: String,
    /// Shown faint, and a press does nothing
    pub disabled: bool,
}

impl ActionButton {
    /// An enabled button with the words `label`.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            disabled: false,
        }
    }

    /// `self`, disabled when `disabled`.
    #[must_use]
    pub const fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// A paid plan offered to a free account: its row.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Offer {
    /// The plan's name (`Pro`), in the label column
    pub name: String,
    /// What it costs (`$20 a month`)
    pub price: String,
    /// What it grants, muted (`5,000 credits`)
    pub credits: String,
    /// Its button, at the row's end
    pub button: ActionButton,
}

/// The plan's actions: the offers, a question, a row of buttons and a
/// status line, each shown only when there is one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlanActions {
    /// A row per plan offered, its button numbered first
    pub offers: Vec<Offer>,
    /// A question over the buttons (`Cancel your Pro plan? …`)
    pub prompt: Option<String>,
    /// A row of buttons, numbered after the offers'
    pub buttons: Vec<ActionButton>,
    /// A line under them: what is under way, what came of it, why it
    /// failed
    pub status: Option<(String, Tone)>,
    /// The button picked with the keys, lit in the accent
    pub picked: Option<usize>,
    /// The button under the pointer, on the hover fill
    pub hovered: Option<usize>,
}

impl PlanActions {
    /// How many buttons there are.
    #[must_use]
    pub fn count(&self) -> usize {
        self.offers.len() + self.buttons.len()
    }

    /// Button `index`, offers first.
    #[must_use]
    pub fn button(&self, index: usize) -> Option<&ActionButton> {
        match index.checked_sub(self.offers.len()) {
            None => self.offers.get(index).map(|offer| &offer.button),
            Some(row) => self.buttons.get(row),
        }
    }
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
    /// Nobody is signed in to zID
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

/// The key of the plan's actions.
#[must_use]
pub fn actions_key() -> Key {
    section_key("plan").child("actions")
}

/// The key of the plan's action button `index`, offers first.
#[must_use]
pub fn action_key(index: usize) -> Key {
    actions_key().child(index)
}

/// What the page tells its host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BillingMessage {
    /// The plan's action button `index` was pressed, offers first
    Pressed(usize),
}

/// The billing page component.
pub struct Billing;

impl Component for Billing {
    type Props = BillingProps;
    type State = ();
    type Message = BillingMessage;

    /// A press on an enabled action button presses it; the buttons are
    /// found in the last frame, `cx.frame`.
    fn update(
        props: &BillingProps,
        _state: &mut (),
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<BillingMessage> {
        let Event::PointerDown { at, .. } = event else {
            return None;
        };
        let BillingBody::Loaded(summary) = &props.body else {
            return None;
        };
        let frame = cx.frame?;
        let actions = &summary.plan.actions;
        (0..actions.count())
            .filter(|&index| actions.button(index).is_some_and(|b| !b.disabled))
            .find(|&index| frame.bounds(&action_key(index)).contains(*at))
            .map(BillingMessage::Pressed)
    }

    fn view(props: &BillingProps, _state: &(), cx: &ViewCx<'_>) -> Node {
        view::view(props, cx)
    }
}
