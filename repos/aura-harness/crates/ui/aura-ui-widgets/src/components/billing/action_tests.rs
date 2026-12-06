//! The plan's actions: the offers and their buttons, the question, the
//! row of buttons and the status line, what is picked and hovered, and a
//! press on an enabled button.

use super::tests::{laid, loaded, look, summary, texts, tree, WIDTH};
use super::*;
use std::time::Instant;
use unicode_width::UnicodeWidthStr;
use zui::{Point, Rect};

fn offer(name: &str, price: &str, credits: &str) -> Offer {
    Offer {
        name: name.into(),
        price: price.into(),
        credits: credits.into(),
        button: ActionButton::new("Subscribe"),
    }
}

/// A free account's page offering three plans.
fn offered(width: usize) -> BillingProps {
    let mut page = summary();
    page.plan.actions = PlanActions {
        offers: vec![
            offer("Pro", "$20 a month", "5,000 credits"),
            offer("Crusader", "$60 a month", "12,000 credits"),
            offer("Sage", "$200 a month", "40,000 credits"),
        ],
        status: Some(("Opening Stripe Checkout for Pro…".into(), Tone::Muted)),
        picked: Some(1),
        hovered: Some(2),
        ..PlanActions::default()
    };
    BillingProps {
        body: loaded(page),
        width,
    }
}

/// A subscriber asked to confirm a cancel.
fn confirming(disabled: bool) -> BillingProps {
    let mut page = summary();
    page.plan.actions = PlanActions {
        prompt: Some("Cancel your Pro plan? It stays on until Jul 15, 2025.".into()),
        buttons: vec![
            ActionButton::new("Keep plan").disabled(disabled),
            ActionButton::new("Cancel plan").disabled(disabled),
        ],
        picked: Some(0),
        ..PlanActions::default()
    };
    BillingProps {
        body: loaded(page),
        width: WIDTH,
    }
}

fn press_at(props: &BillingProps, at: Point) -> Option<BillingMessage> {
    let frame = laid(props);
    let look = look();
    let cx = Cx::new(Instant::now(), Rect::default(), &look).with_frame(&frame);
    let event = Event::PointerDown {
        at,
        button: zui::event::Button::Primary,
    };
    Billing::update(props, &mut (), &event, &cx)
}

/// A point inside button `index`.
fn inside(props: &BillingProps, index: usize) -> Point {
    let bounds = laid(props).bounds(&action_key(index));
    assert!(bounds.w > 0.0, "button {index} is laid out");
    Point::new(bounds.x + 1.0, bounds.y + 0.5)
}

#[test]
fn each_offer_is_a_row_with_its_price_credits_and_button() {
    let node = tree(&offered(WIDTH));
    let text = texts(&node).join("|");
    for shown in ["Pro", "$20 a month", "12,000 credits", "Sage", "Subscribe"] {
        assert!(text.contains(shown), "{shown} missing: {text}");
    }
    let frame = laid(&offered(WIDTH));
    let rows: Vec<f32> = (0..3).map(|i| frame.bounds(&action_key(i)).y).collect();
    assert!(rows.windows(2).all(|w| w[0] < w[1]), "{rows:?}");
    // The buttons line up at the same column.
    let columns: Vec<f32> = (0..3).map(|i| frame.bounds(&action_key(i)).x).collect();
    assert!(columns.iter().all(|x| *x == columns[0]), "{columns:?}");
    // The status line follows the last offer.
    assert!(
        text.contains("Subscribe|Opening Stripe Checkout for Pro…"),
        "{text}"
    );
}

#[test]
fn the_picked_button_is_selected_and_the_hovered_one_lit() {
    let node = tree(&offered(WIDTH));
    let states = |i: usize| node.find(&action_key(i)).expect("a button").states;
    assert!(states(1).contains(zui::State::Selected));
    assert!(!states(0).contains(zui::State::Selected));
    assert!(states(2).contains(zui::State::Hover));
    assert!(!states(1).contains(zui::State::Hover));
}

#[test]
fn the_question_comes_before_its_buttons_numbered_after_the_offers() {
    let props = confirming(false);
    let text = texts(&tree(&props)).join("|");
    let asked = text.find("Cancel your Pro plan?").expect("the question");
    let keep = text.find("Keep plan").expect("its button");
    assert!(asked < keep, "{text}");
    let frame = laid(&props);
    assert!(frame.bounds(&action_key(0)).x < frame.bounds(&action_key(1)).x);
    assert_eq!(
        frame.bounds(&action_key(0)).y,
        frame.bounds(&action_key(1)).y
    );
}

#[test]
fn a_press_on_an_enabled_button_presses_it() {
    let props = offered(WIDTH);
    assert_eq!(
        press_at(&props, inside(&props, 2)),
        Some(BillingMessage::Pressed(2))
    );
    let props = confirming(false);
    assert_eq!(
        press_at(&props, inside(&props, 1)),
        Some(BillingMessage::Pressed(1))
    );
    // The page's top is no button.
    assert_eq!(press_at(&props, Point::new(1.0, 0.5)), None);
}

#[test]
fn a_disabled_button_takes_no_press_and_shows_it() {
    let props = confirming(true);
    assert_eq!(press_at(&props, inside(&props, 1)), None);
    let node = tree(&props);
    let states = node.find(&action_key(1)).expect("a button").states;
    assert!(states.contains(zui::State::Disabled));
}

#[test]
fn offers_stay_on_a_narrow_page() {
    for width in [36, 50, 64, WIDTH] {
        let props = offered(width);
        let frame = laid(&props);
        #[allow(clippy::cast_precision_loss)]
        let edge = width as f32;
        for index in 0..3 {
            let bounds = frame.bounds(&action_key(index));
            assert!(bounds.right() <= edge, "{width}: {bounds:?}");
        }
        for text in texts(&tree(&props)) {
            assert!(text.width() <= width, "{width}: {text}");
        }
    }
}

#[test]
fn buttons_are_counted_and_found_offers_first() {
    let actions = PlanActions {
        offers: vec![offer("Pro", "$20", "5,000")],
        buttons: vec![ActionButton::new("Manage in Stripe")],
        ..PlanActions::default()
    };
    assert_eq!(actions.count(), 2);
    assert_eq!(
        actions.button(0).map(|b| b.label.as_str()),
        Some("Subscribe")
    );
    assert_eq!(
        actions.button(1).map(|b| b.label.as_str()),
        Some("Manage in Stripe")
    );
    assert_eq!(actions.button(2), None);
}
