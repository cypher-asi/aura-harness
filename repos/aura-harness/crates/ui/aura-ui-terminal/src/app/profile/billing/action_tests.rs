//! The plan's actions in the app: which buttons each plan gets, the keys
//! and presses that ask the session, the cancel asked to confirm, the
//! session's answers taken only while awaited, and Done loading the page
//! again.

use super::actions::{base_targets, cancel_question, whole_dollars, ActionStage, Target};
use super::tests::{answer, empty, on_billing, press, sample};
use crate::app::shell::ScreenFocus;
use crate::app::App;
use crate::components::billing::{BillingBody, PlanActions, Tone};
use crate::events::{
    ActionOutcome, BillingAction, BillingRequest, BillingUpdate, PaidPlan, SubscriptionState,
    SubscriptionView, UiCommand, UiEvent, ZosAccountView,
};
use crossterm::event::KeyCode;
use tokio::sync::mpsc;

/// What the app asked of the session about billing since the last call.
fn asked(rx: &mut mpsc::Receiver<UiEvent>) -> Vec<BillingRequest> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            UiEvent::Billing(_, request) => Some(request),
            _ => None,
        })
        .collect()
}

/// An app on Billing with `snapshot` loaded and the page given the keys.
fn in_page(snapshot: crate::events::BillingSnapshot) -> (App, mpsc::Receiver<UiEvent>) {
    let (mut app, mut rx) = on_billing();
    answer(&mut app, snapshot);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.shell.profile.focus, ScreenFocus::Page);
    asked(&mut rx);
    (app, rx)
}

fn tell(app: &mut App, action: BillingAction, outcome: ActionOutcome) {
    app.process_command(UiCommand::Billing(
        app.shell.billing.scope.generation,
        BillingUpdate::Action { action, outcome },
    ));
}

/// The plan's actions as the page shows them.
fn shown(app: &App) -> PlanActions {
    match app.billing_body() {
        BillingBody::Loaded(summary) => summary.plan.actions,
        other => panic!("no page: {other:?}"),
    }
}

fn labels(actions: &PlanActions) -> Vec<String> {
    (0..actions.count())
        .filter_map(|i| actions.button(i).map(|b| b.label.clone()))
        .collect()
}

fn status(app: &App) -> (String, Tone) {
    shown(app).status.expect("a status line")
}

fn subscription(state: Option<SubscriptionState>) -> SubscriptionView {
    SubscriptionView {
        plan: "pro".into(),
        state,
        ..SubscriptionView::default()
    }
}

#[test]
fn each_plan_gets_its_buttons() {
    let subscribe = PaidPlan::ALL.map(Target::Subscribe).to_vec();
    let table = [
        (None, subscribe),
        (
            Some(SubscriptionState::Active),
            vec![Target::Manage, Target::AskCancel],
        ),
        (
            Some(SubscriptionState::PastDue),
            vec![Target::Manage, Target::AskCancel],
        ),
        (Some(SubscriptionState::Cancelled), vec![Target::Manage]),
        (
            Some(SubscriptionState::Other("paused".into())),
            vec![Target::Manage],
        ),
    ];
    for (state, want) in table {
        assert_eq!(
            base_targets(&subscription(state.clone())),
            want,
            "{state:?}"
        );
    }
}

#[test]
fn a_free_account_is_offered_each_paid_plan_with_its_price() {
    let (app, _rx) = in_page(empty());
    let actions = shown(&app);
    let offers: Vec<(&str, &str, &str)> = actions
        .offers
        .iter()
        .map(|o| (o.name.as_str(), o.price.as_str(), o.credits.as_str()))
        .collect();
    assert_eq!(
        offers,
        [
            ("Pro", "$20 a month", "5,000 credits"),
            ("Crusader", "$60 a month", "12,000 credits"),
            ("Sage", "$200 a month", "40,000 credits"),
        ]
    );
    assert_eq!(actions.picked, Some(0), "entering the page picks the first");
    assert_eq!(whole_dollars(1999), "$19.99");
}

#[test]
fn subscribing_asks_once_then_follows_the_sessions_answers() {
    let (mut app, mut rx) = in_page(empty());
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Enter);
    let crusader = BillingAction::Subscribe(PaidPlan::Crusader);
    assert_eq!(asked(&mut rx), [BillingRequest::Act(crusader)]);
    assert_eq!(
        status(&app),
        ("Opening Stripe Checkout for Crusader…".into(), Tone::Muted)
    );
    let actions = shown(&app);
    assert!((0..3).all(|i| actions.button(i).is_some_and(|b| b.disabled)));
    // Pressing again while it is under way asks nothing.
    press(&mut app, KeyCode::Enter);
    assert!(asked(&mut rx).is_empty());

    tell(&mut app, crusader, ActionOutcome::Opened);
    press(&mut app, KeyCode::Enter);
    app.press_billing(2);
    assert!(asked(&mut rx).is_empty(), "checkout is still being watched");
    assert!((0..3).all(|i| shown(&app).button(i).is_some_and(|b| b.disabled)));
    let (line, tone) = status(&app);
    assert!(line.starts_with("Finish subscribing to Crusader"), "{line}");
    assert_eq!(tone, Tone::Plain);

    tell(&mut app, crusader, ActionOutcome::Done);
    assert_eq!(asked(&mut rx), [BillingRequest::Load], "Done reloads");
    assert_eq!(
        status(&app),
        ("You are subscribed to Crusader.".into(), Tone::Success)
    );
}

#[test]
fn portal_buttons_are_available_again_after_launch() {
    let (mut app, mut rx) = in_page(sample());
    app.press_billing(0);
    tell(&mut app, BillingAction::Manage, ActionOutcome::Opened);
    app.press_billing(1);
    assert!(app.is_confirming_cancel());
    assert_eq!(asked(&mut rx), [BillingRequest::Act(BillingAction::Manage)]);
}

#[test]
fn answers_not_awaited_are_dropped() {
    let (mut app, _rx) = in_page(empty());
    // Nothing asked yet.
    tell(&mut app, BillingAction::Cancel, ActionOutcome::Done);
    assert_eq!(app.shell.billing.actions.stage, ActionStage::Idle);
    press(&mut app, KeyCode::Enter);
    // An answer about another action than the one asked.
    let sage = BillingAction::Subscribe(PaidPlan::Sage);
    tell(&mut app, sage, ActionOutcome::Failed("no".into()));
    tell(&mut app, BillingAction::Manage, ActionOutcome::Done);
    let pro = BillingAction::Subscribe(PaidPlan::Pro);
    assert_eq!(app.shell.billing.actions.stage, ActionStage::Pending(pro));
}

#[test]
fn cancelling_asks_first_with_keep_plan_picked() {
    let (mut app, mut rx) = in_page(sample());
    assert_eq!(labels(&shown(&app)), ["Manage in Stripe", "Cancel plan"]);
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Enter);
    assert!(asked(&mut rx).is_empty(), "asking sends nothing");
    let actions = shown(&app);
    assert_eq!(labels(&actions), ["Keep plan", "Cancel plan"]);
    assert_eq!(actions.picked, Some(0));
    assert_eq!(
        actions.prompt.as_deref(),
        Some(cancel_question(&sample().subscription).as_str())
    );
    assert!(actions.prompt.unwrap().contains("until Jul 15, 2025"));
    // A stray Enter keeps the plan.
    press(&mut app, KeyCode::Enter);
    assert!(asked(&mut rx).is_empty());
    assert_eq!(app.shell.billing.actions.stage, ActionStage::Idle);
}

#[test]
fn y_cancels_and_the_answer_shows() {
    let (mut app, mut rx) = in_page(sample());
    app.press_billing(1);
    press(&mut app, KeyCode::Char('y'));
    assert_eq!(asked(&mut rx), [BillingRequest::Act(BillingAction::Cancel)]);
    assert_eq!(status(&app), ("Cancelling your plan…".into(), Tone::Muted));
    tell(&mut app, BillingAction::Cancel, ActionOutcome::NotYet);
    let (line, tone) = status(&app);
    assert!(line.contains("it can take a minute to show"), "{line}");
    assert_eq!(tone, Tone::Warning);
    assert!(asked(&mut rx).is_empty(), "NotYet does not reload");
}

#[test]
fn n_or_esc_keep_the_plan_and_the_page() {
    for key in [KeyCode::Char('n'), KeyCode::Esc] {
        let (mut app, mut rx) = in_page(sample());
        app.press_billing(1);
        press(&mut app, key);
        assert!(asked(&mut rx).is_empty(), "{key:?}");
        assert_eq!(app.shell.billing.actions.stage, ActionStage::Idle);
        assert_eq!(app.shell.profile.focus, ScreenFocus::Page, "{key:?}");
    }
}

#[test]
fn a_done_cancel_reloads_and_says_until_when() {
    let (mut app, mut rx) = in_page(sample());
    app.press_billing(1);
    app.press_billing(1);
    assert_eq!(asked(&mut rx), [BillingRequest::Act(BillingAction::Cancel)]);
    tell(&mut app, BillingAction::Cancel, ActionOutcome::Done);
    assert_eq!(asked(&mut rx), [BillingRequest::Load]);
    let mut cancelled = sample();
    cancelled.subscription.state = Some(SubscriptionState::Cancelled);
    answer(&mut app, cancelled);
    assert_eq!(labels(&shown(&app)), ["Manage in Stripe"]);
    assert_eq!(
        status(&app),
        (
            "Your plan is cancelled. It stays on until Jul 15, 2025.".into(),
            Tone::Success
        )
    );
}

#[test]
fn a_failure_shows_why_until_the_page_is_reloaded() {
    let (mut app, mut rx) = in_page(sample());
    app.press_billing(0);
    assert_eq!(asked(&mut rx), [BillingRequest::Act(BillingAction::Manage)]);
    let why = "The Stripe billing portal could not be opened: No Stripe customer found.";
    tell(
        &mut app,
        BillingAction::Manage,
        ActionOutcome::Failed(why.into()),
    );
    assert_eq!(status(&app), (why.into(), Tone::Error));
    press(&mut app, KeyCode::Char('r'));
    assert_eq!(asked(&mut rx), [BillingRequest::Load]);
    assert_eq!(shown(&app).status, None);
}

#[test]
fn old_replies_cannot_complete_the_new_identitys_load_or_action() {
    fn next(rx: &mut mpsc::Receiver<UiEvent>, expected: BillingRequest) -> u64 {
        std::iter::from_fn(|| rx.try_recv().ok())
            .find_map(|event| match event {
                UiEvent::Billing(scope, request) if request == expected => Some(scope.generation),
                _ => None,
            })
            .expect("billing request")
    }

    let (mut app, mut rx) = in_page(sample());
    let action = BillingAction::Manage;
    app.press_billing(0);
    let old = next(&mut rx, BillingRequest::Act(action));
    app.load_billing();
    assert_eq!(next(&mut rx, BillingRequest::Load), old);

    app.note_sign_in(Some("other"), None);
    let new = next(&mut rx, BillingRequest::Load);
    assert_ne!(old, new);
    app.process_command(UiCommand::Billing(
        old,
        BillingUpdate::Loaded(Box::new(empty())),
    ));
    assert_eq!(app.billing_body(), BillingBody::Loading);
    app.process_command(UiCommand::Billing(
        new,
        BillingUpdate::Loaded(Box::new(sample())),
    ));
    app.press_billing(0);
    assert_eq!(next(&mut rx, BillingRequest::Act(action)), new);
    let opened = BillingUpdate::Action {
        action,
        outcome: ActionOutcome::Opened,
    };
    app.process_command(UiCommand::Billing(old, opened.clone()));
    assert_eq!(
        app.shell.billing.actions.stage,
        ActionStage::Pending(action)
    );
    app.process_command(UiCommand::Billing(new, opened));
    assert_eq!(app.shell.billing.actions.stage, ActionStage::Opened(action));
}

#[test]
fn signing_in_as_someone_else_forgets_the_actions() {
    let (mut app, _rx) = in_page(sample());
    app.press_billing(1);
    assert!(app.is_confirming_cancel());
    let other = ZosAccountView {
        user_id: "someone-else".into(),
        ..ZosAccountView::default()
    };
    app.note_sign_in(Some("other"), Some(&other));
    assert_eq!(app.shell.billing.actions.stage, ActionStage::Idle);
}

#[test]
fn nothing_is_picked_while_the_list_has_the_keys() {
    let (mut app, _rx) = in_page(empty());
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.shell.profile.focus, ScreenFocus::List);
    assert_eq!(shown(&app).picked, None);
}
