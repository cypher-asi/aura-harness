//! An open plan document follows the plan as the agent moves its todos on.
//!
//! The document is read from the plan's file once, when it opens. The
//! plan's todos then move as the agent works ([`UiCommand::SetPlan`],
//! [`UiCommand::UpsertPlan`], [`UiCommand::SetPlans`]); without following
//! them the open document kept showing the todos as they were when it
//! opened. A cloud member's plan opens from its machine's file, which
//! nothing updates as it works, so it takes the listed copy's states too.
//!
//! [`UiCommand::SetPlan`]: crate::events::UiCommand::SetPlan
//! [`UiCommand::UpsertPlan`]: crate::events::UiCommand::UpsertPlan
//! [`UiCommand::SetPlans`]: crate::events::UiCommand::SetPlans

use super::{PlanDoc, PlanLayout};
use crate::app::{App, DetailView};
use crate::events::PlanView;
use std::path::Path;

impl PlanDoc {
    /// Whether `view` is this document's plan: its workspace-relative path
    /// is the one shown, or the one the file ends with.
    fn shows(&self, view: &PlanView) -> bool {
        !view.path.is_empty()
            && (self.path == view.path || self.file.ends_with(Path::new(&view.path)))
    }

    /// Give each todo the state of its step in `view`, when `view` is this
    /// document's plan: by position when both list as many, else by the
    /// first line of what it says. Returns whether a state changed.
    pub(crate) fn follow(&mut self, view: &PlanView) -> bool {
        if !self.shows(view) {
            return false;
        }
        let by_position = view.todos.len() == self.todos.len();
        let mut changed = false;
        for (at, todo) in self.todos.iter_mut().enumerate() {
            let step = if by_position {
                view.todos.get(at)
            } else {
                let needle = first_line(&todo.content);
                view.todos
                    .iter()
                    .find(|step| !needle.is_empty() && first_line(&step.content) == needle)
            };
            if let Some(step) = step.filter(|step| step.state != todo.state) {
                todo.state = step.state;
                changed = true;
            }
        }
        if changed {
            // Its rows show the old marks; lay them out again.
            self.layout = PlanLayout::default();
        }
        changed
    }
}

/// The first line of `text`, trimmed.
fn first_line(text: &str) -> &str {
    text.lines().next().map_or("", str::trim)
}

impl App {
    /// Move the open plan document's todos on to `view`'s, when it shows
    /// that plan.
    pub(crate) fn follow_open_plan(&mut self, view: &PlanView) {
        let Some(DetailView::Plan(doc)) = self.detail.view.as_mut() else {
            return;
        };
        if doc.follow(view) {
            self.ticks.redraw = true;
        }
    }

    /// Move a plan document read on a cloud agent's machine on to the
    /// listed copy of its plan: the machine's file lags the steps the hub
    /// follows as the agent works.
    pub(crate) fn follow_listed_plan(&self, doc: &mut PlanDoc) {
        if let Some(view) = self.task_list.plans().iter().find(|view| doc.shows(view)) {
            doc.follow(view);
        }
    }
}
