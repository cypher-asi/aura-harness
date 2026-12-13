//! A `create_plan` call drawn as its plan card
//! ([`crate::components::PlanCard`]) instead of a step: a block of its
//! own whose every row opens the plan, but its chevron's columns, which
//! fold it.
//!
//! Only the newest plan card of a chat starts open; every earlier one
//! starts folded, so a new plan folds the one before it. A card the user
//! folded or opened stays as they left it ([`plan_card_open`]).

use super::layout::Stale;
use super::stream::Laid;
use crate::app::{ToggleRow, ToggleTarget};
use crate::components::{saved_plan_path, Activity, Message, PlanCard};
use crate::events::{PlanView, TodoView};
use crate::Theme;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// The steps of the plans the app knows, by path, as they stand now: the
/// plan the agent on screen works to, then those its TASKS panel lists.
/// A plan card lays itself over its plan's steps, so its marks move as
/// the plan's count does ([`PlanCard::follow`]); a card's block hashes
/// those steps into its revision, so it is laid out again when they move
/// and only then.
#[derive(Debug, Default)]
pub(crate) struct LivePlans {
    /// What they were made from, to make them again only on a change
    print: u64,
    steps: HashMap<String, Vec<TodoView>>,
}

impl LivePlans {
    /// The fingerprint of `plans`: each one's path, and its steps' words
    /// and states.
    pub(crate) fn print_of<'p>(plans: impl Iterator<Item = &'p PlanView>) -> u64 {
        let mut hasher = std::hash::DefaultHasher::new();
        for plan in plans {
            plan.path.hash(&mut hasher);
            for step in &plan.todos {
                (&step.content, step.state).hash(&mut hasher);
            }
        }
        hasher.finish()
    }

    /// The steps of `plans`, the first listed of each path kept;
    /// `print` their [`Self::print_of`].
    pub(crate) fn of<'p>(plans: impl Iterator<Item = &'p PlanView>, print: u64) -> Self {
        let mut steps = HashMap::new();
        for plan in plans {
            (steps.entry(plan.path.clone())).or_insert_with(|| plan.todos.clone());
        }
        Self { print, steps }
    }

    /// The fingerprint they were made with.
    pub(crate) const fn print(&self) -> u64 {
        self.print
    }

    /// The steps of the plan the plan card `message` saved, if it is one
    /// and the plan is known.
    pub(crate) fn card_steps(&self, message: &Message) -> Option<&[TodoView]> {
        let Some(Activity::Tool(step)) = message.activity_step() else {
            return None;
        };
        self.steps.get(saved_plan_path(step)?).map(Vec::as_slice)
    }
}

impl<'a> Stale<'a> {
    /// The block, when it is a plan card, laid over its plan's steps in
    /// `plans`, which its revision then covers.
    pub(super) fn following(mut self, plans: &'a LivePlans) -> Self {
        let [member] = self.members else {
            return self;
        };
        if self.plan_open.is_none() {
            return self;
        }
        let Some(steps) = plans.card_steps(member) else {
            return self;
        };
        let mut hasher = std::hash::DefaultHasher::new();
        self.revision.hash(&mut hasher);
        for step in steps {
            (&step.content, step.state).hash(&mut hasher);
        }
        self.revision = hasher.finish();
        self.plan_steps = Some(steps);
        self
    }
}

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
