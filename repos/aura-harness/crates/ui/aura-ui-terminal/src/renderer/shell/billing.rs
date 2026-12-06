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
//! The page has nothing to pick; it scrolls by rows, kept so its bottom
//! never rises above the body's.

use super::super::zui_form::{cells, lay_out, paint_body};
use crate::components::billing::{billing_key, rules, Billing, BillingProps};
use crate::{App, Theme};
use aura_ui_widgets::zui_look;
use ratatui::{layout::Rect, Frame};
use std::time::Instant;
use zui::style::Tokens;
use zui::{Component, ViewCx};

/// Draw the billing page inside `inner`, the page panel's border.
pub(super) fn draw(frame: &mut Frame, inner: Rect, app: &mut App, theme: &Theme) {
    if inner.width == 0 || inner.height == 0 {
        return;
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
}
