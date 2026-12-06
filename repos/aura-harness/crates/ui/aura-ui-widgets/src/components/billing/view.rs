//! The billing page's node tree: a column of sections, each a zui-kit
//! [`ListHeading`] over rows of fixed-width columns, the columns padded
//! and cut to the page's width so nothing runs past its edge.

use super::{
    actions_key, billing_key, section_key, BillingBody, BillingProps, BillingSummary, Fact,
    HistoryRow, PaymentRow, PaymentsBody, PlanCard, Tone, AMOUNT_COLUMNS, DATE_COLUMNS,
    KIND_COLUMNS, LABEL_COLUMNS, LOADING, NO_HISTORY, NO_PAYMENTS, RETRY, SIGNED_OUT,
    VALUE_COLUMNS,
};
use crate::components::info::wrap;
use crate::components::truncate_line;
use unicode_width::UnicodeWidthStr;
use zui::component::{Marks, Run};
use zui::{Component, Node, ViewCx};
use zui_kit::{ListHeading, ListHeadingProps, ListHeadingState};

/// Columns a row's inset takes, one each side.
const INSET: usize = 2;

/// The page: one note, or the four sections with a blank row between.
pub(super) fn view(props: &BillingProps, cx: &ViewCx<'_>) -> Node {
    let page = Node::column().key(billing_key()).class("billing");
    let room = props.width.saturating_sub(INSET).max(1);
    let page = match &props.body {
        BillingBody::Loading => page.child(note(LOADING, Tone::Muted)),
        BillingBody::SignedOut => page.child(paragraph(SIGNED_OUT, room, Tone::Muted)),
        BillingBody::Failed(why) => page
            .child(paragraph(why, room, Tone::Error))
            .child(note(RETRY, Tone::Muted)),
        BillingBody::Loaded(summary) => page.children(sections(summary, room, cx)),
    };
    Node::column().fill_width().child(page)
}

fn sections(summary: &BillingSummary, room: usize, cx: &ViewCx<'_>) -> Vec<Node> {
    let history_count = (!summary.history.is_empty()).then(|| summary.history.len().to_string());
    vec![
        section("credits", "Credits", None, cx)
            .children(summary.credits.iter().map(|f| fact(f, room))),
        section("plan", "Plan", None, cx).children(plan(&summary.plan, room)),
        section("history", "History", history_count, cx).children(history(summary, room)),
        section("payments", "Payments", None, cx).children(payments(&summary.payments, room)),
    ]
}

/// A section keyed `name` under its heading.
fn section(name: &str, label: &str, count: Option<String>, cx: &ViewCx<'_>) -> Node {
    let mut heading = ListHeadingProps::new(section_key(name).child("heading"), label);
    heading.count = count;
    Node::column()
        .key(section_key(name))
        .class("billing-section")
        .child(ListHeading::view(
            &heading,
            &ListHeadingState::default(),
            cx,
        ))
}

/// `text` padded with spaces or cut to `columns`.
fn fit(text: &str, columns: usize) -> String {
    let cut = truncate_line(text, columns);
    let pad = columns.saturating_sub(cut.width());
    format!("{cut}{}", " ".repeat(pad))
}

/// `text` cut to `columns` and right-aligned in them.
fn fit_right(text: &str, columns: usize) -> String {
    let cut = truncate_line(text, columns);
    let pad = columns.saturating_sub(cut.width());
    format!("{}{cut}", " ".repeat(pad))
}

/// A row's text in `tone`.
fn cell(text: String, class: &'static str, tone: Tone) -> Node {
    Node::text(text).class(class).variant(tone.variant())
}

/// One line of the page's own.
fn note(text: &str, tone: Tone) -> Node {
    Node::row()
        .class("billing-row")
        .child(cell(text.to_string(), "billing-note", tone))
}

/// `text` wrapped to `room` columns, a note each line.
fn lines(text: &str, room: usize, tone: Tone) -> Vec<Node> {
    wrap(text, room).iter().map(|l| note(l, tone)).collect()
}

/// `text` wrapped to `room` columns as one block, its lines together.
fn paragraph(text: &str, room: usize, tone: Tone) -> Node {
    Node::column().children(lines(text, room, tone))
}

/// A fact: its label, its value in its tone, its detail muted.
fn fact(fact: &Fact, room: usize) -> Node {
    let label = fit(&fact.label, LABEL_COLUMNS);
    let rest = room.saturating_sub(LABEL_COLUMNS + 1).max(1);
    let row = Node::row()
        .class("billing-row")
        .child(cell(label, "billing-label", Tone::Muted));
    match &fact.detail {
        Some(detail) => {
            let value_room = VALUE_COLUMNS.min(rest);
            let detail_room = rest.saturating_sub(value_room + 1);
            let row = row.child(cell(
                fit(&fact.value, value_room),
                "billing-value",
                fact.tone,
            ));
            if detail_room == 0 {
                return row;
            }
            row.child(cell(
                truncate_line(detail, detail_room),
                "billing-detail",
                Tone::Muted,
            ))
        }
        None => row.child(cell(
            truncate_line(&fact.value, rest),
            "billing-value",
            fact.tone,
        )),
    }
}

/// The plan's name and state, its facts, the reserved actions row and
/// its note.
fn plan(card: &PlanCard, room: usize) -> Vec<Node> {
    let name = Run {
        text: fit(&card.name, LABEL_COLUMNS),
        marks: Marks {
            bold: true,
            ..Marks::NONE
        },
        ..Run::default()
    };
    let mut head = Node::row()
        .class("billing-row")
        .child(Node::rich(vec![name]).class("billing-plan-name"));
    if let Some((word, tone)) = &card.state {
        let rest = room.saturating_sub(LABEL_COLUMNS + 1).max(1);
        head = head.child(cell(truncate_line(word, rest), "billing-value", *tone));
    }
    let mut nodes = vec![head];
    nodes.extend(card.facts.iter().map(|f| fact(f, room)));
    // Empty for now: subscribing and cancelling go here.
    nodes.push(Node::row().key(actions_key()).class("billing-actions"));
    if let Some(text) = &card.note {
        nodes.extend(lines(text, room, Tone::Muted));
    }
    nodes
}

fn history(summary: &BillingSummary, room: usize) -> Vec<Node> {
    if summary.history.is_empty() {
        return vec![note(NO_HISTORY, Tone::Muted)];
    }
    let mut nodes: Vec<Node> = summary
        .history
        .iter()
        .map(|r| history_row(r, room))
        .collect();
    if let Some(more) = &summary.history_more {
        nodes.extend(lines(more, room, Tone::Muted));
    }
    nodes
}

/// Date, kind, description, amount, balance after.
fn history_row(row: &HistoryRow, room: usize) -> Node {
    let fixed = DATE_COLUMNS + KIND_COLUMNS + 2 * AMOUNT_COLUMNS + 4;
    let description = room.saturating_sub(fixed).max(1);
    let amount_tone = if row.credit {
        Tone::Success
    } else {
        Tone::Plain
    };
    Node::row()
        .class("billing-row")
        .child(cell(
            fit(&row.date, DATE_COLUMNS),
            "billing-date",
            Tone::Muted,
        ))
        .child(cell(
            fit(&row.kind, KIND_COLUMNS),
            "billing-kind",
            Tone::Muted,
        ))
        .child(cell(
            fit(&row.description, description),
            "billing-value",
            Tone::Plain,
        ))
        .child(cell(
            fit_right(&row.amount, AMOUNT_COLUMNS),
            "billing-amount",
            amount_tone,
        ))
        .child(cell(
            fit_right(&row.balance, AMOUNT_COLUMNS),
            "billing-detail",
            Tone::Muted,
        ))
}

fn payments(body: &PaymentsBody, room: usize) -> Vec<Node> {
    match body {
        PaymentsBody::Listed(rows) if rows.is_empty() => vec![note(NO_PAYMENTS, Tone::Muted)],
        PaymentsBody::Listed(rows) => rows.iter().map(|r| payment_row(r, room)).collect(),
        PaymentsBody::Unavailable(why) => lines(why, room, Tone::Muted),
    }
}

/// Date, amount, status, description.
fn payment_row(row: &PaymentRow, room: usize) -> Node {
    let fixed = DATE_COLUMNS + AMOUNT_COLUMNS + KIND_COLUMNS + 3;
    let description = room.saturating_sub(fixed).max(1);
    Node::row()
        .class("billing-row")
        .child(cell(
            fit(&row.date, DATE_COLUMNS),
            "billing-date",
            Tone::Muted,
        ))
        .child(cell(
            fit_right(&row.amount, AMOUNT_COLUMNS),
            "billing-amount",
            Tone::Plain,
        ))
        .child(cell(
            fit(&row.status, KIND_COLUMNS),
            "billing-kind",
            row.status_tone,
        ))
        .child(cell(
            truncate_line(&row.description, description),
            "billing-detail",
            Tone::Muted,
        ))
}
