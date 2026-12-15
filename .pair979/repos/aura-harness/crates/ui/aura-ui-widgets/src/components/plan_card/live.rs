//! A plan card following its plan's progress.
//!
//! A card is read from its `create_plan` call, so on its own its to-dos
//! stand as the call wrote them: not started. The plan's steps then move
//! as its agent works (the plan the app shows under the chat and in the
//! TASKS panel, [`TodoView`]s), and the chat lays the card over them
//! ([`PlanCard::follow`]), so its marks tick off and show the step under
//! way as the plan's count moves.
//!
//! A plan never gains or loses to-dos as it is built, so a plan with as
//! many steps as the card has to-dos goes by position. Otherwise each
//! to-do takes the state of the step that reads as it does.

use super::{one_line, PlanCard, PLAN_TOOL};
use crate::components::{ToolStatus, ToolStep};
use aura_ui::events::TodoView;

/// What the first line of a `create_plan` call's output starts with,
/// before the workspace-relative path it saved the plan at.
const SAVED_PREFIX: &str = "Plan saved: ";

/// The workspace-relative path the `create_plan` call `step` saved its
/// plan at, once it has: the plan whose progress its card follows.
#[must_use]
pub fn saved_plan_path(step: &ToolStep) -> Option<&str> {
    if step.name != PLAN_TOOL || step.status != ToolStatus::Success {
        return None;
    }
    let first = step.result.as_deref()?.lines().next()?;
    let path = first.strip_prefix(SAVED_PREFIX)?.trim();
    (!path.is_empty()).then_some(path)
}

impl PlanCard {
    /// Give each to-do the state of its step in `steps`, the plan's
    /// steps as they stand now: by position when there are as many, else
    /// the step reading as it does. A to-do with no such step keeps its
    /// state.
    pub fn follow(&mut self, steps: &[TodoView]) {
        let by_position = steps.len() == self.todos.len();
        for (at, todo) in self.todos.iter_mut().enumerate() {
            let step = if by_position {
                steps.get(at)
            } else {
                steps
                    .iter()
                    .find(|step| reads_as(&step.content, &todo.content))
            };
            if let Some(step) = step {
                todo.state = step.state;
            }
        }
    }
}

/// Whether a plan step reading `content` is the to-do reading `todo`: the
/// same words on one line, or `todo` after the `Phase N:` prefix the card
/// took off.
fn reads_as(content: &str, todo: &str) -> bool {
    let content = one_line(content);
    content == todo || (!todo.is_empty() && content.ends_with(todo))
}
