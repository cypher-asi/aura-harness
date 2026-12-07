//! The billing page's tree and layout, with no renderer: each body, the
//! sections and their empty lines, the columns lining up and nothing
//! running past the page's edge.

use super::*;
use crate::themes::Theme;
use std::time::Instant;
use unicode_width::UnicodeWidthStr;
use zui::layout::MonoMeasure;
use zui::style::Tokens;
use zui::Rect;

pub(super) const WIDTH: usize = 80;

pub(super) fn look() -> zui::Theme {
    crate::zui_look::theme(&Theme::default()).extend("billing", &Tokens::new(), &rules())
}

pub(super) fn tree(props: &BillingProps) -> Node {
    let look = look();
    Billing::view(props, &(), &ViewCx::new(Instant::now(), &look))
}

pub(super) fn laid(props: &BillingProps) -> zui::Frame {
    let look = look();
    let width = f32::from(u16::try_from(props.width).unwrap_or(u16::MAX));
    zui::render(
        &tree(props),
        &look,
        Rect::new(0.0, 0.0, width, 400.0),
        &MonoMeasure::CELLS,
    )
}

pub(super) fn texts(node: &Node) -> Vec<String> {
    node.walk()
        .filter_map(|n| match &n.content {
            zui::component::Content::Text(text) => Some(text.clone()),
            zui::component::Content::Rich(runs) => {
                Some(runs.iter().map(|run| run.text.as_str()).collect())
            }
            _ => None,
        })
        .collect()
}

fn shown(body: BillingBody) -> String {
    texts(&tree(&BillingProps { body, width: WIDTH })).join("|")
}

pub(super) fn summary() -> BillingSummary {
    BillingSummary {
        credits: vec![
            Fact::new("Balance", "12,345 credits").detail("$123.45"),
            Fact::new("Auto-refill", "off").tone(Tone::Muted),
        ],
        plan: PlanCard {
            name: "Pro".into(),
            state: Some(("active".into(), Tone::Success)),
            facts: vec![Fact::new("Renews", "Jul 15, 2025")],
            note: None,
            actions: PlanActions::default(),
        },
        history: vec![HistoryRow {
            date: "Jun 20, 2025".into(),
            kind: "usage".into(),
            description: "A description long enough that it must be cut at the edge".repeat(2),
            amount: "−250".into(),
            credit: false,
            balance: "12,345".into(),
        }],
        history_more: Some("Older activity is not shown.".into()),
        payments: PaymentsBody::Listed(vec![PaymentRow {
            date: "Jun 15, 2025".into(),
            amount: "$20.00".into(),
            status: "succeeded".into(),
            status_tone: Tone::Success,
            description: "Pro plan".into(),
        }]),
    }
}

pub(super) fn loaded(summary: BillingSummary) -> BillingBody {
    BillingBody::Loaded(Box::new(summary))
}

#[test]
fn each_state_body_says_what_it_is() {
    assert_eq!(shown(BillingBody::Loading), LOADING);
    assert!(shown(BillingBody::SignedOut).contains("Sign in to zOS"));
    let failed = shown(BillingBody::Failed(
        "Billing is unavailable right now.".into(),
    ));
    assert!(failed.contains("Billing is unavailable right now."));
    assert!(failed.ends_with(RETRY));
}

#[test]
fn a_failure_is_in_the_failure_colour_and_the_retry_muted() {
    let node = tree(&BillingProps {
        body: BillingBody::Failed("down".into()),
        width: WIDTH,
    });
    let notes: Vec<&Node> = node
        .walk()
        .filter(|n| n.has_class("billing-note"))
        .collect();
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0].variants, vec!["error"]);
    assert_eq!(notes[1].variants, vec!["muted"]);
}

#[test]
fn a_loaded_page_has_four_sections_in_order() {
    let frame = laid(&BillingProps {
        body: loaded(summary()),
        width: WIDTH,
    });
    let tops: Vec<f32> = ["credits", "plan", "history", "payments"]
        .iter()
        .map(|name| frame.bounds(&section_key(name)).y)
        .collect();
    assert!(tops.windows(2).all(|pair| pair[0] < pair[1]), "{tops:?}");
}

#[test]
fn empty_history_and_payments_say_so() {
    let mut empty = summary();
    empty.history.clear();
    empty.history_more = None;
    empty.payments = PaymentsBody::Listed(Vec::new());
    let text = shown(loaded(empty));
    assert!(text.contains(NO_HISTORY), "{text}");
    assert!(text.contains(NO_PAYMENTS), "{text}");
}

#[test]
fn unavailable_payments_show_why_and_the_rest_of_the_page() {
    let mut partial = summary();
    partial.payments = PaymentsBody::Unavailable("Payments could not be read right now.".into());
    let text = shown(loaded(partial));
    assert!(text.contains("Payments could not be read right now."));
    assert!(text.contains("12,345 credits"));
}

#[test]
fn a_plan_without_actions_has_an_empty_actions_column() {
    let node = tree(&BillingProps {
        body: loaded(summary()),
        width: WIDTH,
    });
    let actions = node.find(&actions_key()).expect("the actions column");
    assert!(actions.children.is_empty());
}

#[test]
fn no_row_runs_past_the_page() {
    for width in [40, 60, WIDTH] {
        let frame = laid(&BillingProps {
            body: loaded(summary()),
            width,
        });
        let page = frame.bounds(&billing_key());
        #[allow(clippy::cast_precision_loss)]
        let edge = width as f32;
        assert!(page.right() <= edge, "{width}: {page:?}");
        let node = tree(&BillingProps {
            body: loaded(summary()),
            width,
        });
        for text in texts(&node) {
            assert!(text.width() <= width, "{width}: {text}");
        }
    }
}

#[test]
fn the_values_line_up_after_the_labels() {
    let node = tree(&BillingProps {
        body: loaded(summary()),
        width: WIDTH,
    });
    let labels: Vec<String> = node
        .walk()
        .filter(|n| n.has_class("billing-label"))
        .map(|n| texts(n).concat())
        .collect();
    assert!(!labels.is_empty());
    assert!(labels.iter().all(|label| label.width() == LABEL_COLUMNS));
}

#[test]
fn each_tone_names_its_variant() {
    for (tone, variant) in [
        (Tone::Plain, "plain"),
        (Tone::Muted, "muted"),
        (Tone::Success, "success"),
        (Tone::Warning, "warning"),
        (Tone::Error, "error"),
    ] {
        assert_eq!(tone.variant(), variant);
    }
}
