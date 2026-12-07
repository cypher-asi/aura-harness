//! Profile › Billing's plan actions on screen: a golden of each stage
//! (offers on the free plan, asking to confirm a cancel, a checkout under
//! way, Checkout opened, a subscription done, a failure), the picked
//! button lit, and a click on a painted button pressing it.

use super::*;
use crate::app::profile::billing::actions::ActionStage;
use crate::app::profile::billing::tests::{empty, sample};
use crate::app::profile::BILLING_AREA;
use crate::events::{ActionOutcome, BillingAction, BillingUpdate, PaidPlan, UiCommand};
use crate::ShellApp;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;

const WIDTH: u16 = 120;
const HEIGHT: u16 = 48;

/// An app on Billing with `snapshot` loaded and the page given the keys.
fn billing_app(snapshot: crate::events::BillingSnapshot) -> crate::App {
    let mut app = app_with_model(None);
    app.switch_shell_app(ShellApp::Profile);
    app.pick_shell_area(BILLING_AREA);
    app.process_command(UiCommand::Billing(BillingUpdate::Loaded(Box::new(
        snapshot,
    ))));
    press(&mut app, KeyCode::Enter);
    app
}

fn press(app: &mut crate::App, code: KeyCode) {
    app.handle_key(KeyEvent::new(code, KeyModifiers::empty()));
}

fn tell(app: &mut crate::App, action: BillingAction, outcome: ActionOutcome) {
    app.process_command(UiCommand::Billing(BillingUpdate::Action {
        action,
        outcome,
    }));
}

fn draw(app: &mut crate::App) -> Buffer {
    let backend = ratatui::backend::TestBackend::new(WIDTH, HEIGHT);
    let mut terminal = ratatui::Terminal::new(backend).expect("a test terminal");
    terminal
        .draw(|frame| super::super::render(frame, app, &test_theme()))
        .expect("drawn");
    terminal.backend().buffer().clone()
}

fn shown(buffer: &Buffer) -> String {
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn golden(app: &mut crate::App, name: &str, wants: &[&str]) {
    let buffer = draw(app);
    let text = shown(&buffer);
    for want in wants {
        assert!(text.contains(want), "{want:?} missing:\n{text}");
    }
    crate::golden_tests::check_in("profile", name, &buffer);
}

const CRUSADER: BillingAction = BillingAction::Subscribe(PaidPlan::Crusader);

#[test]
fn each_subscribing_stage_matches_its_golden() {
    let mut app = billing_app(empty());
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Enter);
    golden(
        &mut app,
        "billing.checkout_pending",
        &[
            "Crusader",
            "$60 a month",
            "Opening Stripe Checkout for Crusader…",
        ],
    );

    let url = "https://checkout.stripe.com/c/pay/cs_test_1".to_string();
    tell(
        &mut app,
        CRUSADER,
        ActionOutcome::Opened { url, opened: true },
    );
    golden(
        &mut app,
        "billing.checkout_opened",
        &["Finish subscribing to Crusader in Stripe Checkout"],
    );

    tell(&mut app, CRUSADER, ActionOutcome::Done);
    let mut subscribed = sample();
    subscribed.subscription.plan = "crusader".into();
    subscribed.subscription.monthly_credits = PaidPlan::Crusader.monthly_credits();
    subscribed.subscription.monthly_price_cents = Some(PaidPlan::Crusader.monthly_price_cents());
    app.process_command(UiCommand::Billing(BillingUpdate::Loaded(Box::new(
        subscribed,
    ))));
    golden(
        &mut app,
        "billing.subscribed",
        &[
            "You are subscribed to Crusader.",
            "Manage in Stripe",
            "Cancel plan",
        ],
    );
}

#[test]
fn each_cancelling_stage_matches_its_golden() {
    let mut app = billing_app(sample());
    app.press_billing(1);
    golden(
        &mut app,
        "billing.confirm_cancel",
        &[
            "Cancel your Pro plan? It stays on until Jul 15, 2025",
            "Keep plan",
        ],
    );

    press(&mut app, KeyCode::Char('y'));
    tell(
        &mut app,
        BillingAction::Cancel,
        ActionOutcome::Failed("Your plan could not be cancelled: No active subscription".into()),
    );
    golden(
        &mut app,
        "billing.action_failed",
        &["Your plan could not be cancelled: No active subscription"],
    );
}

#[test]
fn the_picked_button_is_lit_in_the_accent() {
    let mut app = billing_app(empty());
    press(&mut app, KeyCode::Right);
    let buffer = draw(&mut app);
    let crusader = row_of(&buffer, "Crusader ");
    let pro = row_of(&buffer, "Pro ");
    let (_, picked) = find_cell(&buffer, crusader, "Subscribe").expect("Crusader's button");
    let (_, other) = find_cell(&buffer, pro, "Subscribe").expect("Pro's button");
    let theme = test_theme();
    assert_eq!(picked.fg, Some(theme.colors.success), "the accent");
    assert_ne!(other.fg, picked.fg);
}

#[test]
fn a_click_on_a_painted_button_presses_it() {
    let mut app = billing_app(empty());
    // From the list, as a pointer user would be.
    press(&mut app, KeyCode::Esc);
    let buffer = draw(&mut app);
    let y = row_of(&buffer, "Sage ");
    let (x, _) = find_cell(&buffer, y, "Subscribe").expect("Sage's button");
    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: x + 1,
        row: y,
        modifiers: KeyModifiers::empty(),
    };
    app.handle_mouse(click);
    assert_eq!(
        app.shell.billing.actions.stage,
        ActionStage::Pending(BillingAction::Subscribe(PaidPlan::Sage))
    );
    // A click beside the buttons presses none.
    let mut app = billing_app(sample());
    let buffer = draw(&mut app);
    let y = row_of(&buffer, "Monthly credits");
    app.handle_mouse(MouseEvent { row: y, ..click });
    assert_eq!(app.shell.billing.actions.stage, ActionStage::Idle);
}
