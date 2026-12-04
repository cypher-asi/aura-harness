//! A `create_plan` call drawn as its plan card
//! ([`crate::components::PlanCard`]) instead of a step: a block of its
//! own whose every row opens the plan.

use super::stream::Laid;
use crate::app::{ToggleRow, ToggleTarget};
use crate::components::{Activity, Message, PlanCard};
use crate::Theme;

/// The plan card `message` shows as, when it is a `create_plan` call
/// still running or done.
pub(crate) fn plan_card(message: &Message) -> Option<PlanCard> {
    match message.activity_step()? {
        Activity::Tool(step) => PlanCard::of(step),
        Activity::Thinking(_) => None,
    }
}

/// The rows of `card`, `message`'s, `width` columns wide, and a toggle
/// on each that opens it. While it is written its label shimmers at
/// `frame`, when the theme animates.
pub(super) fn card_lines(
    (message, card): (&Message, &PlanCard),
    width: usize,
    theme: &Theme,
    (frame, hosted): (usize, bool),
) -> (Laid, Vec<ToggleRow>) {
    let shimmer = theme.animate_spinners.then_some(frame);
    let lines = card.lines(width, theme, (shimmer, hosted));
    let target = ToggleTarget::Plan(message.version().0);
    let toggles = (0..lines.len())
        .map(|line| ToggleRow {
            line,
            target,
            open: false,
        })
        .collect();
    (Laid::of(lines), toggles)
}
