//! Profile › Billing in the app: when it loads, what it does with the
//! session's answers, its keys, and the snapshot turned into the page's
//! texts.

use super::summary::{credits_text, day, dollars, grouped, kind_word, payment_status, plan_name};
use super::{summary::summary, BillingState, Loaded, RELOAD_AFTER};
use crate::app::profile::BILLING_AREA;
use crate::app::shell::{ScreenFocus, ShellApp};
use crate::app::tests_support::app_with_agents;
use crate::app::App;
use crate::components::billing::{BillingBody, PaymentsBody, Tone};
use crate::events::{
    BillingRequest, BillingSnapshot, BillingUpdate, CreditKind, CreditTransactionView, CreditsView,
    PaymentView, PaymentsView, SubscriptionState, SubscriptionView, UiCommand, UiEvent, UsageView,
    UsageWindow, ZosAccountView,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// 2025-06-15 00:00 UTC.
pub(crate) const JUNE_15: i64 = 1_749_945_600_000;
const DAY: i64 = 86_400_000;

/// A Pro subscriber's snapshot: a usage, a plan grant and a payment.
pub(crate) fn sample() -> BillingSnapshot {
    BillingSnapshot {
        credits: CreditsView {
            balance_cents: 1_234_567,
            lifetime_purchased_cents: 1_000_000,
            lifetime_granted_cents: 300_000,
            lifetime_used_cents: 65_433,
            auto_refill: false,
        },
        subscription: SubscriptionView {
            plan: "pro".into(),
            state: Some(SubscriptionState::Active),
            monthly_credits: 5000,
            monthly_price_cents: Some(2000),
            period_start_ms: Some(JUNE_15),
            period_end_ms: Some(JUNE_15 + 30 * DAY),
        },
        usage: Some(UsageView {
            since_ms: JUNE_15,
            used_cents: 250,
            window: UsageWindow::Period,
        }),
        transactions: vec![
            transaction(5, CreditKind::Usage, -250, "claude-sonnet-5-5"),
            transaction(
                0,
                CreditKind::SubscriptionGrant,
                5000,
                "Pro monthly credits",
            ),
        ],
        transactions_more: false,
        payments: PaymentsView::Listed {
            payments: vec![PaymentView {
                id: "pi_1".into(),
                amount_cents: 2000,
                currency: "usd".into(),
                status: "succeeded".into(),
                description: Some("Pro plan".into()),
                at_ms: Some(JUNE_15),
            }],
            more: false,
        },
    }
}

/// A free account with no history and no payments.
pub(crate) fn empty() -> BillingSnapshot {
    BillingSnapshot {
        credits: CreditsView::default(),
        subscription: SubscriptionView {
            plan: "mortal".into(),
            monthly_credits: 2500,
            monthly_price_cents: Some(0),
            ..SubscriptionView::default()
        },
        usage: None,
        transactions: Vec::new(),
        transactions_more: false,
        payments: PaymentsView::Listed {
            payments: Vec::new(),
            more: false,
        },
    }
}

fn transaction(day_n: i64, kind: CreditKind, amount: i64, what: &str) -> CreditTransactionView {
    CreditTransactionView {
        id: format!("tx-{day_n}"),
        kind,
        amount_cents: amount,
        balance_after_cents: 1_234_567,
        description: what.into(),
        at_ms: Some(JUNE_15 + day_n * DAY),
    }
}

/// An app on Profile › Billing and the events it sent getting there.
pub(super) fn on_billing() -> (App, mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = app_with_agents();
    app.switch_shell_app(ShellApp::Profile);
    app.pick_shell_area(BILLING_AREA);
    (app, rx)
}

pub(super) fn loads_sent(rx: &mut mpsc::Receiver<UiEvent>) -> usize {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter(|event| matches!(event, UiEvent::Billing(_, BillingRequest::Load)))
        .count()
}

pub(super) fn press(app: &mut App, code: KeyCode) {
    app.handle_key(KeyEvent::new(code, KeyModifiers::empty()));
}

pub(super) fn answer(app: &mut App, snapshot: BillingSnapshot) {
    app.process_command(UiCommand::Billing(
        app.shell.billing.scope.generation,
        BillingUpdate::Loaded(Box::new(snapshot)),
    ));
}

#[test]
fn opening_billing_asks_once_and_shows_the_answer() {
    let (mut app, mut rx) = on_billing();
    assert_eq!(loads_sent(&mut rx), 1);
    assert_eq!(app.billing_body(), BillingBody::Loading);
    answer(&mut app, sample());
    assert!(matches!(app.billing_body(), BillingBody::Loaded(_)));
    // Back to it within a minute: nothing is asked again.
    app.pick_shell_area(0);
    app.pick_shell_area(BILLING_AREA);
    assert_eq!(loads_sent(&mut rx), 0);
}

#[test]
fn other_areas_ask_for_nothing() {
    let (mut app, mut rx) = app_with_agents();
    app.switch_shell_app(ShellApp::Profile);
    app.pick_shell_area(1);
    assert_eq!(loads_sent(&mut rx), 0);
}

#[test]
fn an_answer_nobody_waits_for_is_dropped() {
    let (mut app, _rx) = app_with_agents();
    answer(&mut app, sample());
    assert_eq!(app.shell.billing.state, BillingState::Idle);
}

#[test]
fn signed_out_and_failed_answers_show_their_bodies() {
    let (mut app, _rx) = on_billing();
    app.process_command(UiCommand::Billing(
        app.shell.billing.scope.generation,
        BillingUpdate::SignedOut,
    ));
    assert_eq!(app.billing_body(), BillingBody::SignedOut);
    press(&mut app, KeyCode::Char('r'));
    app.process_command(UiCommand::Billing(
        app.shell.billing.scope.generation,
        BillingUpdate::Failed {
            message: "Billing is unavailable right now.".into(),
        },
    ));
    assert_eq!(
        app.billing_body(),
        BillingBody::Failed("Billing is unavailable right now.".into())
    );
}

#[test]
fn r_loads_again_and_the_last_page_stays_meanwhile() {
    let (mut app, mut rx) = on_billing();
    answer(&mut app, sample());
    loads_sent(&mut rx);
    press(&mut app, KeyCode::Char('r'));
    assert_eq!(loads_sent(&mut rx), 1);
    assert!(matches!(
        app.shell.billing.state,
        BillingState::Loading(Some(_))
    ));
    assert!(matches!(app.billing_body(), BillingBody::Loaded(_)));
}

#[test]
fn a_page_a_minute_old_loads_again_and_a_failed_one_always() {
    let now = Instant::now();
    let loaded = |age: Duration| {
        BillingState::Loaded(Loaded {
            snapshot: Box::new(sample()),
            at: now.checked_sub(age).unwrap_or(now),
        })
    };
    assert!(BillingState::Idle.needs_load(now));
    assert!(!loaded(Duration::from_secs(5)).needs_load(now));
    assert!(loaded(RELOAD_AFTER).needs_load(now));
    assert!(BillingState::Failed("x".into()).needs_load(now));
    assert!(BillingState::SignedOut.needs_load(now));
    assert!(!BillingState::Loading(None).needs_load(now));
}

#[test]
fn a_new_sign_in_forgets_the_page_and_loads_it_again() {
    let (mut app, mut rx) = on_billing();
    answer(&mut app, sample());
    loads_sent(&mut rx);
    app.process_command(UiCommand::SetModels {
        options: Vec::new(),
        current: String::new(),
        route: None,
        user: Some("Ada".into()),
        account: Some(ZosAccountView {
            zid: "0://ada".into(),
            user_id: "u-1".into(),
            signed_in_at_ms: JUNE_15,
        }),
        linked: Vec::new(),
        plans: Vec::new(),
        thinking: None,
    });
    assert_eq!(loads_sent(&mut rx), 1);
    assert_eq!(app.billing_body(), BillingBody::Loading);
}

#[test]
fn the_page_takes_the_keys_and_scrolls() {
    let (mut app, _rx) = on_billing();
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.shell.profile.focus, ScreenFocus::Page);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::PageDown);
    assert_eq!(app.billing_scroll(), 11);
    press(&mut app, KeyCode::Up);
    assert_eq!(app.billing_scroll(), 10);
    press(&mut app, KeyCode::Home);
    assert_eq!(app.billing_scroll(), 0);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.shell.profile.focus, ScreenFocus::List);
    // In the list the arrows still pick areas.
    press(&mut app, KeyCode::Down);
    assert_eq!(app.shell.profile.area, BILLING_AREA + 1);
}

#[test]
fn numbers_dates_and_names_read_as_the_page_shows_them() {
    let cases = [
        (grouped(0), "0"),
        (grouped(999), "999"),
        (grouped(1_234_567), "1,234,567"),
        (grouped(-1000), "−1,000"),
        (credits_text(1), "1 credit"),
        (credits_text(12_345), "12,345 credits"),
        (dollars(12_345), "$123.45"),
        (dollars(5), "$0.05"),
        (dollars(-50), "−$0.50"),
        (day(Some(JUNE_15)), "Jun 15, 2025"),
        (day(None), "—"),
        (plan_name("mortal"), "Mortal (free)"),
        (plan_name("crusader"), "Crusader"),
        (kind_word(&CreditKind::SubscriptionGrant), "plan grant"),
        (
            kind_word(&CreditKind::Other("cash_back".into())),
            "cash back",
        ),
    ];
    for (got, want) in cases {
        assert_eq!(got, want);
    }
    assert_eq!(payment_status("succeeded"), ("paid".into(), Tone::Success));
    assert_eq!(
        payment_status("requires_payment_method"),
        ("not paid".into(), Tone::Warning)
    );
}

#[test]
fn a_subscriber_sees_the_period_renewal_and_price() {
    let page = summary(&sample());
    assert_eq!(page.plan.name, "Pro");
    assert_eq!(page.plan.state, Some(("active".into(), Tone::Success)));
    let facts: Vec<(&str, &str)> = page
        .plan
        .facts
        .iter()
        .map(|f| (f.label.as_str(), f.value.as_str()))
        .collect();
    assert_eq!(
        facts,
        [
            ("Period", "Jun 15, 2025 – Jul 15, 2025"),
            ("Renews", "Jul 15, 2025"),
            ("Monthly credits", "5,000 credits"),
            ("Price", "$20.00 a month"),
        ]
    );
    assert_eq!(page.plan.note, None);
    assert_eq!(page.credits[1].label, "Used this period");
    assert_eq!(page.history[0].amount, "−250");
    assert!(!page.history[0].credit);
    assert_eq!(page.history[1].amount, "+5,000");
    assert!(page.history[1].credit);
}

#[test]
fn a_cancelled_plan_says_when_it_ends() {
    let mut cancelled = sample();
    cancelled.subscription.state = Some(SubscriptionState::Cancelled);
    let page = summary(&cancelled);
    assert_eq!(page.plan.state, Some(("cancelled".into(), Tone::Warning)));
    assert!(page.plan.facts.iter().any(|f| f.label == "Ends"));
}

#[test]
fn a_free_account_says_it_has_no_subscription() {
    let page = summary(&empty());
    assert_eq!(page.plan.name, "Mortal (free)");
    assert_eq!(page.plan.state, None);
    assert_eq!(
        page.plan.note.as_deref(),
        Some("No subscription: free plan, 2,500 credits each month.")
    );
    assert!(page.history.is_empty());
    assert_eq!(page.payments, PaymentsBody::Listed(Vec::new()));
    // Without usage the row is left out rather than shown short.
    assert!(page
        .credits
        .iter()
        .all(|f| !f.label.starts_with("Used this")));
    assert_eq!(page.credits[0].tone, Tone::Error);
}
