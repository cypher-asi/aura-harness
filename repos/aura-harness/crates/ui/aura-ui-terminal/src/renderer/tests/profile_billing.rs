//! Profile › Billing on screen: the widgets' `Billing` zui component in
//! the page panel, a golden of each state (loading, signed out, failed,
//! a free account with nothing yet, a subscriber, payments unavailable),
//! its colours, and the page scrolling inside its body.

use super::*;
use crate::app::profile::billing::tests::{empty, sample};
use crate::app::profile::BILLING_AREA;
use crate::events::{BillingUpdate, PaymentsView, UiCommand};
use crate::ShellApp;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;

const WIDTH: u16 = 120;
const HEIGHT: u16 = 48;

fn billing_app() -> crate::App {
    let mut app = app_with_model(None);
    app.switch_shell_app(ShellApp::Profile);
    app.pick_shell_area(BILLING_AREA);
    app
}

fn draw(app: &mut crate::App, height: u16) -> Buffer {
    let backend = ratatui::backend::TestBackend::new(WIDTH, height);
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

fn answer(app: &mut crate::App, update: BillingUpdate) {
    app.process_command(UiCommand::Billing(
        app.shell.billing.scope.generation,
        update,
    ));
}

fn golden(app: &mut crate::App, name: &str, wants: &[&str]) {
    let buffer = draw(app, HEIGHT);
    let text = shown(&buffer);
    for want in wants {
        assert!(text.contains(want), "{want:?} missing:\n{text}");
    }
    crate::golden_tests::check_in("profile", name, &buffer);
}

#[test]
fn each_state_matches_its_golden() {
    let mut app = billing_app();
    golden(
        &mut app,
        "billing.loading",
        &["BILLING", "Loading your billing"],
    );

    answer(&mut app, BillingUpdate::SignedOut);
    golden(&mut app, "billing.signed_out", &["Sign in to zOS"]);

    app.load_billing();
    answer(
        &mut app,
        BillingUpdate::Failed {
            message: "The gateway at https://aura-router.onrender.com does not serve billing yet."
                .into(),
        },
    );
    golden(
        &mut app,
        "billing.failed",
        &["does not serve billing yet", "Press r to try again."],
    );

    app.load_billing();
    answer(&mut app, BillingUpdate::Loaded(Box::new(empty())));
    golden(
        &mut app,
        "billing.empty",
        &[
            "No subscription: free plan, 2,500 credits each month.",
            "No credit activity yet.",
            "No payments yet.",
        ],
    );

    app.load_billing();
    answer(&mut app, BillingUpdate::Loaded(Box::new(sample())));
    golden(
        &mut app,
        "billing.loaded",
        &[
            "12,345.67",
            "1,234,567 credits",
            "Used this period",
            "Jun 15, 2025 – Jul 15, 2025",
            "$20.00 a month",
            "claude-sonnet-5-5",
            "+5,000",
            "paid",
        ],
    );
}

#[test]
fn unavailable_payments_leave_the_rest_of_the_page() {
    let mut app = billing_app();
    let mut snapshot = sample();
    snapshot.payments = PaymentsView::Unavailable("Payments could not be read right now.".into());
    answer(&mut app, BillingUpdate::Loaded(Box::new(snapshot)));
    golden(
        &mut app,
        "billing.payments_unavailable",
        &["Payments could not be read right now.", "1,234,567 credits"],
    );
}

#[test]
fn values_take_their_tones() {
    let mut app = billing_app();
    answer(&mut app, BillingUpdate::Loaded(Box::new(sample())));
    let buffer = draw(&mut app, HEIGHT);
    let theme = test_theme();
    let color_of = |text: &str| {
        let y = row_of(&buffer, text);
        find_cell(&buffer, y, text).map(|(_, style)| style.fg)
    };
    assert_eq!(color_of("active"), Some(Some(theme.colors.success)));
    assert_eq!(color_of("+5,000"), Some(Some(theme.colors.success)));
    assert_eq!(color_of("paid"), Some(Some(theme.colors.success)));
}

#[test]
fn the_page_scrolls_inside_its_body_and_no_further() {
    let mut app = billing_app();
    answer(&mut app, BillingUpdate::Loaded(Box::new(sample())));
    let press =
        |app: &mut crate::App, code| app.handle_key(KeyEvent::new(code, KeyModifiers::empty()));
    press(&mut app, KeyCode::Enter);
    let top = shown(&draw(&mut app, 24));
    assert!(top.contains("CREDITS"), "{top}");
    press(&mut app, KeyCode::End);
    let bottom = shown(&draw(&mut app, 24));
    assert!(bottom.contains("PAYMENTS"), "{bottom}");
    assert!(!bottom.contains("CREDITS"), "{bottom}");
    // End scrolled only as far as the last row needs.
    let scrolled = app.billing_scroll();
    assert!(scrolled > 0 && scrolled < 100, "{scrolled}");
}
