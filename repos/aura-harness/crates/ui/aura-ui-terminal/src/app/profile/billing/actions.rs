//! The plan's actions on Profile › Billing: subscribing to a paid plan
//! through Stripe Checkout, managing the plan in the Stripe billing
//! portal, and cancelling it after the user confirms
//! (`docs/billing.md`, Subscribing and cancelling).
//!
//! # Stages
//!
//! * **Idle**: the buttons the plan gets ([`base_targets`]): Subscribe
//!   for each paid plan on the free plan; Manage in Stripe and Cancel plan
//!   for an active or past-due one; Manage in Stripe alone for one that is
//!   cancelled.
//! * **Confirming**: Cancel plan asks first, Keep plan picked, so a stray
//!   Enter never cancels.
//! * **Pending**: asked of the session; the buttons are disabled.
//! * **Opened**: a Stripe page is open in the browser (or its link
//!   shown); after Checkout the session watches for the subscription.
//! * **Done**, **NotYet**, **Failed**: what came of it. Done loads the
//!   page again, so the buttons follow the new plan.
//!
//! An answer is taken only while the stage waits for that same action
//! ([`ActionStage::awaits`]); any other is dropped.

use super::summary::{credits_text, day, dollars, plan_name};
use crate::app::App;
use crate::components::billing::{ActionButton, Offer, PlanActions, Tone};
use crate::events::{
    ActionOutcome, BillingAction, BillingRequest, PaidPlan, SubscriptionState, SubscriptionView,
    UiEvent,
};

/// Where the plan's actions stand.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum ActionStage {
    /// Nothing asked
    #[default]
    Idle,
    /// Asked whether to cancel the plan
    Confirming,
    /// Asked of the session, no answer yet
    Pending(BillingAction),
    /// A Stripe page was opened, or its link is shown
    Opened {
        action: BillingAction,
        url: String,
        opened: bool,
    },
    /// z-billing shows the change
    Done(BillingAction),
    /// Stripe took it but z-billing did not show it in time
    NotYet(BillingAction),
    /// It failed: why
    Failed(String),
}

impl ActionStage {
    /// Whether an answer about `action` is still awaited.
    pub(crate) fn awaits(&self, action: BillingAction) -> bool {
        match self {
            Self::Pending(waiting) => *waiting == action,
            // After Checkout the session watches for the subscription.
            Self::Opened {
                action: opened @ BillingAction::Subscribe(_),
                ..
            } => *opened == action,
            _ => false,
        }
    }

    /// Whether what it says is an outcome the user has read, to clear on a
    /// reload.
    const fn is_finished(&self) -> bool {
        matches!(self, Self::Done(_) | Self::NotYet(_) | Self::Failed(_))
    }
}

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    /// Open Stripe Checkout for the plan
    Subscribe(PaidPlan),
    /// Open the Stripe billing portal
    Manage,
    /// Ask whether to cancel
    AskCancel,
    /// Leave the plan as it is
    KeepPlan,
    /// Cancel at the end of the period
    ConfirmCancel,
}

impl Target {
    fn label(self) -> &'static str {
        match self {
            Self::Subscribe(_) => "Subscribe",
            Self::Manage => "Manage in Stripe",
            Self::AskCancel | Self::ConfirmCancel => "Cancel plan",
            Self::KeepPlan => "Keep plan",
        }
    }
}

/// The plan's actions: the stage and the button picked with the keys.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PlanActionsState {
    pub(crate) stage: ActionStage,
    pub(crate) picked: usize,
}

/// The buttons a plan in `sub` gets when nothing is asked.
pub(crate) fn base_targets(sub: &SubscriptionView) -> Vec<Target> {
    match &sub.state {
        None => PaidPlan::ALL.into_iter().map(Target::Subscribe).collect(),
        Some(SubscriptionState::Active | SubscriptionState::PastDue) => {
            vec![Target::Manage, Target::AskCancel]
        }
        Some(SubscriptionState::Cancelled | SubscriptionState::Other(_)) => vec![Target::Manage],
    }
}

/// The buttons at `stage` for a plan in `sub`.
pub(crate) fn targets(sub: &SubscriptionView, stage: &ActionStage) -> Vec<Target> {
    match stage {
        ActionStage::Confirming | ActionStage::Pending(BillingAction::Cancel) => {
            vec![Target::KeepPlan, Target::ConfirmCancel]
        }
        _ => base_targets(sub),
    }
}

impl App {
    /// The plan's buttons now, offers first; none unless a page shows.
    pub(crate) fn billing_targets(&self) -> Vec<Target> {
        self.shown_billing().map_or_else(Vec::new, |snapshot| {
            targets(&snapshot.subscription, &self.shell.billing.actions.stage)
        })
    }

    /// Press button `index` of the plan's actions.
    pub(crate) fn press_billing(&mut self, index: usize) {
        if matches!(self.shell.billing.actions.stage, ActionStage::Pending(_)) {
            return;
        }
        let Some(&target) = self.billing_targets().get(index) else {
            return;
        };
        self.shell.billing.actions.picked = index;
        match target {
            Target::Subscribe(plan) => self.act_on_billing(BillingAction::Subscribe(plan)),
            Target::Manage => self.act_on_billing(BillingAction::Manage),
            Target::ConfirmCancel => self.act_on_billing(BillingAction::Cancel),
            Target::AskCancel => {
                self.shell.billing.actions.stage = ActionStage::Confirming;
                self.shell.billing.actions.picked = 0;
            }
            Target::KeepPlan => self.keep_billing_plan(),
        }
        self.request_redraw();
    }

    /// Leave the plan as it is: back from asking whether to cancel.
    pub(crate) fn keep_billing_plan(&mut self) {
        self.shell.billing.actions = PlanActionsState::default();
        self.request_redraw();
    }

    /// Whether the page is asking whether to cancel.
    pub(crate) fn is_confirming_cancel(&self) -> bool {
        self.shell.billing.actions.stage == ActionStage::Confirming
    }

    /// Move the picked button `by` (left when negative), within the row.
    pub(crate) fn move_billing_pick(&mut self, by: isize) {
        let last = self.billing_targets().len().saturating_sub(1);
        let picked = &mut self.shell.billing.actions.picked;
        *picked = picked.saturating_add_signed(by).min(last);
        self.request_redraw();
    }

    /// Ask the session for `action`.
    fn act_on_billing(&mut self, action: BillingAction) {
        self.shell.billing.actions.stage = ActionStage::Pending(action);
        self.send_command_event(UiEvent::Billing(BillingRequest::Act(action)));
    }

    /// The session's answer about `action`; dropped unless the stage waits
    /// for it. Done loads the page again.
    pub(crate) fn billing_action_update(&mut self, action: BillingAction, outcome: ActionOutcome) {
        if !self.shell.billing.actions.stage.awaits(action) {
            return;
        }
        self.shell.billing.actions.stage = match outcome {
            ActionOutcome::Opened { url, opened } => ActionStage::Opened {
                action,
                url,
                opened,
            },
            ActionOutcome::Done => ActionStage::Done(action),
            ActionOutcome::NotYet => ActionStage::NotYet(action),
            ActionOutcome::Failed(why) => ActionStage::Failed(why),
        };
        if matches!(self.shell.billing.actions.stage, ActionStage::Done(_)) {
            self.load_billing();
        }
        self.request_redraw();
    }

    /// A reload clears an outcome already read.
    pub(crate) fn clear_finished_billing_action(&mut self) {
        if self.shell.billing.actions.stage.is_finished() {
            self.shell.billing.actions.stage = ActionStage::Idle;
        }
    }

    /// The plan's actions as the page shows them: lit as picked only
    /// while the page has the keys, `hovered` on the hover fill.
    pub(crate) fn billing_plan_actions(
        &self,
        sub: &SubscriptionView,
        focused: bool,
        hovered: Option<usize>,
    ) -> PlanActions {
        let actions = &self.shell.billing.actions;
        let disabled = matches!(actions.stage, ActionStage::Pending(_));
        let buttons = targets(sub, &actions.stage);
        let picked = actions.picked.min(buttons.len().saturating_sub(1));
        let mut shown = PlanActions {
            prompt: (actions.stage == ActionStage::Confirming).then(|| cancel_question(sub)),
            status: status(&actions.stage, sub),
            picked: (focused && !buttons.is_empty()).then_some(picked),
            hovered,
            ..PlanActions::default()
        };
        for target in buttons {
            let button = ActionButton::new(target.label()).disabled(disabled);
            match target {
                Target::Subscribe(plan) => shown.offers.push(offer(plan, button)),
                _ => shown.buttons.push(button),
            }
        }
        shown
    }
}

/// A paid plan's offer row.
fn offer(plan: PaidPlan, button: ActionButton) -> Offer {
    Offer {
        name: plan.name().to_string(),
        price: format!("{} a month", whole_dollars(plan.monthly_price_cents())),
        credits: credits_text(plan.monthly_credits()),
        button,
    }
}

/// `cents` as dollars, without cents when there are none: `$20`.
pub(crate) fn whole_dollars(cents: i64) -> String {
    let full = dollars(cents);
    match full.strip_suffix(".00") {
        Some(whole) => whole.to_string(),
        None => full,
    }
}

/// The plan's name and when its period ends, as a sentence's end.
fn until(sub: &SubscriptionView) -> String {
    match sub.period_end_ms {
        Some(_) => format!("until {}", day(sub.period_end_ms)),
        None => "until the end of this period".to_string(),
    }
}

/// What Cancel plan asks.
pub(crate) fn cancel_question(sub: &SubscriptionView) -> String {
    format!(
        "Cancel your {} plan? It stays on {}, then does not renew. Nothing is charged.",
        plan_name(&sub.plan),
        until(sub)
    )
}

/// The status line at `stage`, and its tone.
fn status(stage: &ActionStage, sub: &SubscriptionView) -> Option<(String, Tone)> {
    let line = match stage {
        ActionStage::Idle | ActionStage::Confirming => return None,
        ActionStage::Pending(action) => (pending(*action), Tone::Muted),
        ActionStage::Opened {
            action,
            url,
            opened,
        } => (opened_line(*action, url, *opened), Tone::Plain),
        ActionStage::Done(BillingAction::Cancel) => (
            format!("Your plan is cancelled. It stays on {}.", until(sub)),
            Tone::Success,
        ),
        ActionStage::Done(action) => (done(*action), Tone::Success),
        ActionStage::NotYet(action) => (not_yet(*action), Tone::Warning),
        ActionStage::Failed(why) => (why.clone(), Tone::Error),
    };
    Some(line)
}

fn pending(action: BillingAction) -> String {
    match action {
        BillingAction::Subscribe(plan) => {
            format!("Opening Stripe Checkout for {}…", plan.name())
        }
        BillingAction::Manage => "Opening the Stripe billing portal…".to_string(),
        BillingAction::Cancel => "Cancelling your plan…".to_string(),
    }
}

fn opened_line(action: BillingAction, url: &str, opened: bool) -> String {
    match (action, opened) {
        (BillingAction::Subscribe(plan), true) => format!(
            "Finish subscribing to {} in Stripe Checkout in your browser. This page updates \
             once you have paid.",
            plan.name()
        ),
        (BillingAction::Subscribe(plan), false) => format!(
            "Open this link to subscribe to {} in Stripe Checkout. This page updates once you \
             have paid: {url}",
            plan.name()
        ),
        (_, true) => "The Stripe billing portal is open in your browser. Press r to reload \
                      after changes."
            .to_string(),
        (_, false) => format!(
            "Open this link for the Stripe billing portal, then press r to reload after \
             changes: {url}"
        ),
    }
}

fn done(action: BillingAction) -> String {
    match action {
        BillingAction::Subscribe(plan) => format!("You are subscribed to {}.", plan.name()),
        BillingAction::Manage | BillingAction::Cancel => "Your plan is changed.".to_string(),
    }
}

fn not_yet(action: BillingAction) -> String {
    match action {
        BillingAction::Cancel => "Stripe accepted the cancel; it can take a minute to show. \
                                  Press r to reload."
            .to_string(),
        _ => "Stripe has not reported a payment yet. If you paid, press r to reload in a minute."
            .to_string(),
    }
}
