//! Profile › Billing on screen: the widgets' [`Billing`] zui component
//! laid out at the page body's width and painted into its cells
//! (`zui_form`), as Dev's Features page and an integration's page are.
//!
//! ```text
//! ┌──────────────────────────────────────────────────────┐
//! │ BILLING                                              │
//! ├──────────────────────────────────────────────────────┤
//! │ CREDITS                                              │
//! │ Balance            12,345 credits     $123.45        │
//! │ Used this period   250 credits        $2.50 since …  │
//! │                                                      │
//! │ PLAN                                                 │
//! │ Pro                active                            │
//! ```
//!
//! The page scrolls by rows, kept so its bottom never rises above the
//! body's. The plan's buttons are its only targets: where each was
//! painted, cut to the body, goes back to the shell for the pointer, by
//! the button's index.

use super::super::zui_form::{cells, lay_out, paint_body};
use crate::components::billing::{
    action_key, billing_key, rules, Billing, BillingBody, BillingProps,
};
use crate::{App, Theme};
use aura_ui_widgets::zui_look;
use ratatui::{layout::Rect, Frame};
use std::time::Instant;
use zui::style::Tokens;
use zui::{Component, ViewCx};

/// Draw the billing page inside `inner`, the page panel's border, and
/// return where each of the plan's buttons went with its index.
pub(super) fn draw(
    frame: &mut Frame,
    inner: Rect,
    app: &mut App,
    theme: &Theme,
) -> Vec<(Rect, usize)> {
    if inner.width == 0 || inner.height == 0 {
        return Vec::new();
    }
    let look = zui_look::theme(theme).extend(theme.name.clone(), &Tokens::new(), &rules());
    let props = BillingProps {
        body: app.billing_body(),
        width: usize::from(inner.width),
    };
    let node = Billing::view(&props, &(), &ViewCx::new(Instant::now(), &look));
    let whole = lay_out(&node, &look, props.width, 0);
    let height = cells(whole.bounds(&billing_key()).bottom());
    let top = app
        .billing_scroll()
        .min(height.saturating_sub(inner.height));
    app.set_billing_scroll(top);
    let shown = lay_out(&node, &look, props.width, top);
    paint_body(frame.buffer_mut(), inner, &shown, theme);
    button_spots(&shown, buttons(&props), inner)
}

/// How many buttons the plan's actions have.
fn buttons(props: &BillingProps) -> usize {
    match &props.body {
        BillingBody::Loaded(summary) => summary.plan.actions.count(),
        _ => 0,
    }
}

/// Each of the `count` buttons' cells inside `inner`, from `shown`, the
/// page laid out scrolled; a button scrolled out of the body is left out.
fn button_spots(shown: &zui::Frame, count: usize, inner: Rect) -> Vec<(Rect, usize)> {
    (0..count)
        .filter_map(|index| {
            let bounds = shown.bounds(&action_key(index));
            let top = cells(bounds.y.max(0.0)).min(inner.height);
            let bottom = cells(bounds.bottom().max(0.0)).min(inner.height);
            let left = cells(bounds.x.max(0.0)).min(inner.width);
            let right = cells(bounds.right().max(0.0)).min(inner.width);
            (bounds.h > 0.0 && bottom > top && right > left).then(|| {
                let rect = Rect::new(inner.x + left, inner.y + top, right - left, bottom - top);
                (rect, index)
            })
        })
        .collect()
}
