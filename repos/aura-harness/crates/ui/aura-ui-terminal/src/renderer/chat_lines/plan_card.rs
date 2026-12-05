//! A `create_plan` call drawn as its plan card
//! ([`crate::components::PlanCard`]) instead of a step: a block of its
//! own whose every row opens the plan, but its chevron's columns, which
//! fold it.
//!
//! Only the newest plan card of a chat starts open; every earlier one
//! starts folded, so a new plan folds the one before it. A card the user
//! folded or opened stays as they left it ([`plan_card_open`]).

use super::stream::Laid;
use crate::app::{ToggleRow, ToggleTarget};
use crate::components::{Activity, Message, PlanCard};
use crate::Theme;
use std::collections::HashMap;

/// The plan card `message` shows as, when it is a `create_plan` call
/// still running or done.
pub(crate) fn plan_card(message: &Message) -> Option<PlanCard> {
    match message.activity_step()? {
        Activity::Tool(step) => PlanCard::of(step),
        Activity::Thinking(_) => None,
    }
}

/// Whether `message` shows as a plan card, without reading its call's
/// arguments as [`plan_card`] does.
pub(crate) fn is_plan_card(message: &Message) -> bool {
    matches!(message.activity_step(), Some(Activity::Tool(step)) if PlanCard::is_card(step))
}

/// The id of the newest plan card of `shown`, a chat's messages in order.
pub(super) fn newest_plan_card(shown: &[&Message]) -> Option<u64> {
    (shown.iter().rev())
        .find(|message| is_plan_card(message))
        .map(|message| message.version().0)
}

/// Whether plan card `id` is open: as the user left it in `chosen`, by
/// card, else when it is the chat's newest plan card, `newest`.
pub(crate) fn plan_card_open(chosen: &HashMap<u64, bool>, newest: Option<u64>, id: u64) -> bool {
    chosen.get(&id).copied().unwrap_or(newest == Some(id))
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
