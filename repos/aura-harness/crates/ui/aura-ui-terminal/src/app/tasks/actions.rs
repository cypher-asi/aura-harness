//! What the TASKS tab's rows open, and clicks on them.

use super::TaskRow;
use crate::app::context_menu::{MenuItem, MenuTarget, RowMenu};
use crate::app::processes::on_row_icon;
use crate::app::{contains, App, NotificationType, SideScope};

impl App {
    /// Open the highlighted row: a plan's file; the agent doing a todo,
    /// else the plan at the todo; the agent of a task or a round's first
    /// request; the agent an item was given to. The No Plan header has
    /// nothing to open, so it folds.
    pub(in crate::app) fn open_selected_task_row(&mut self) {
        match self.task_list.rows.get(self.task_list.selected).copied() {
            Some(TaskRow::Plan { plan: None, .. }) => self.task_list.toggle_selected(),
            Some(TaskRow::Plan { .. }) => self.open_selected_plan(),
            Some(TaskRow::Todo { plan, todo, .. }) => match self.todo_row_agent(plan, todo) {
                Some((id, name)) => self.open_assigned_agent(&id, &name),
                None => self.open_selected_plan(),
            },
            Some(TaskRow::Item {
                task, item, link, ..
            }) => {
                if let Some((id, name)) = self.item_row_agent(task, item, link) {
                    self.open_assigned_agent(&id, &name);
                }
            }
            Some(TaskRow::Task { .. } | TaskRow::Round { .. }) => {
                self.open_selected_task_agent();
            }
            Some(TaskRow::Day { .. }) => {
                let selected = self.task_list.selected;
                self.task_list.toggle_day(selected);
            }
            None => {}
        }
    }

    /// Show the agent doing the highlighted task in the chat; a task with
    /// no agent opens nothing.
    pub(in crate::app) fn open_selected_task_agent(&mut self) {
        let Some(task) = self.task_list.selected_task() else {
            return;
        };
        let (id, name) = (task.agent_id.clone(), task.agent_name.clone());
        self.open_assigned_agent(&id, &name);
    }

    /// Show agent `agent_id`, called `name`, in the chat. A member of the
    /// open channel, archived or not, opens as a click on its MEMBERS row
    /// does ([`Self::open_channel_member`]): its row is highlighted and
    /// its chat shows in the channel, with nothing to ask when it is on
    /// screen already. Any other agent takes the agent app to it, or says
    /// it is already open. An empty id opens nothing.
    pub(in crate::app) fn open_assigned_agent(&mut self, agent_id: &str, name: &str) {
        if agent_id.is_empty() {
            return;
        }
        if let Some(index) = self.channel_member_index(agent_id) {
            self.open_channel_member(index);
            return;
        }
        if agent_id == self.active_agent_id {
            self.notifications.show(Some((
                format!("{name} is already open"),
                NotificationType::Success,
            )));
            return;
        }
        self.request_agent_switch(agent_id.to_string());
    }

    /// The agent doing todo `todo` of plan `plan`, as `(id, name)`: the
    /// agent of the task doing it, else the agent it was given to.
    fn todo_row_agent(&self, plan: usize, todo: usize) -> Option<(String, String)> {
        let list = &self.task_list;
        let todo = list.plans.get(plan)?.todos.get(todo)?;
        let by_task = todo
            .task
            .as_deref()
            .and_then(|id| list.tasks.iter().find(|task| task.id == id))
            .filter(|task| !task.agent_id.is_empty())
            .map(|task| (task.agent_id.clone(), task.agent_name.clone()));
        by_task.or_else(|| self.assignee_agent(todo.assignee.as_deref()?))
    }

    /// The agent item `item` of task `task` was given to, as `(id,
    /// name)`, else the agent of the task doing it (`link`); never the
    /// agent of the request the item is on.
    fn item_row_agent(
        &self,
        task: usize,
        item: usize,
        link: Option<usize>,
    ) -> Option<(String, String)> {
        let list = &self.task_list;
        let assigned = list
            .item(task, item)
            .and_then(|item| item.assignee.as_deref())
            .and_then(|assignee| self.assignee_agent(assignee));
        assigned.or_else(|| {
            link.and_then(|link| list.tasks.get(link))
                .filter(|task| !task.agent_id.is_empty())
                .map(|task| (task.agent_id.clone(), task.agent_name.clone()))
        })
    }

    /// Open the plan of the highlighted row: the plan itself on a header
    /// or todo; on a task, or an item of a request, the plan it works on,
    /// at the todo it was handed, else its group's plan. The No Plan group
    /// has none.
    pub(in crate::app) fn open_selected_row_plan(&mut self) {
        if self.task_list.selected_plan().is_some() {
            self.open_selected_plan();
            return;
        }
        let own = self
            .task_list
            .selected_task()
            .and_then(|task| Some((task.plan.clone()?, task.plan_todo.clone())));
        let group = || {
            self.task_list
                .selected_group_plan()
                .map(|plan| (plan.path.clone(), None))
        };
        match own.or_else(group) {
            Some((plan, todo)) => self.open_plan_at(&plan, todo.as_deref()),
            None => self.warn("No plan to open"),
        }
    }

    /// Highlight the task doing the highlighted todo or item, or say why
    /// it can't: the row is neither, no task does it, it is the plan's
    /// build, the scope hides the task, or the task is not loaded.
    pub(in crate::app) fn jump_to_todo_task(&mut self) {
        let list = &self.task_list;
        let task = match list.rows.get(list.selected) {
            Some(&TaskRow::Todo { plan, todo, .. }) => list
                .plans
                .get(plan)
                .and_then(|plan| plan.todos.get(todo))
                .and_then(|todo| todo.task.clone()),
            Some(&TaskRow::Item {
                task, item, link, ..
            }) => link
                .and_then(|link| list.tasks.get(link))
                .map(|linked| linked.id.clone())
                .or_else(|| list.item(task, item).and_then(|item| item.task.clone())),
            _ => {
                self.warn("Select a todo to jump to its task");
                return;
            }
        };
        let Some(task) = task else {
            self.warn("No task is doing this todo");
            return;
        };
        if list.is_hidden_build(&task) {
            self.warn("This todo is part of the plan's build");
            return;
        }
        if self.task_list.select_task(&task) {
            return;
        }
        let list = &self.task_list;
        let is_loaded = list.tasks().iter().any(|listed| listed.id == task);
        let is_scoped = list.scoped_tasks().any(|listed| listed.id == task);
        if is_loaded && !is_scoped {
            self.warn(format!(
                "Another agent is doing this todo; the {} button lists it",
                SideScope::BUTTON
            ));
        } else {
            self.warn("That todo's task isn't loaded");
        }
    }

    /// Show `message` as a warning.
    fn warn(&mut self, message: impl Into<String>) {
        self.notifications
            .show(Some((message.into(), NotificationType::Warning)));
    }

    /// The menu of the TASKS row at a screen cell, highlighting it: open
    /// the plan the row is of (the No Plan group has none), and on a todo
    /// or an item, go to the task doing it.
    pub(in crate::app) fn task_menu_at(&mut self, column: u16, row: u16) -> Option<RowMenu> {
        let index = self.task_row_at(column, row)?;
        let target = *self.task_list.rows.get(index)?;
        if matches!(target, TaskRow::Day { .. }) {
            return None;
        }
        self.task_list.select(index);
        let plan = !matches!(target, TaskRow::Plan { plan: None, .. });
        let task = matches!(target, TaskRow::Todo { .. } | TaskRow::Item { .. });
        let offered = [(MenuItem::OpenPlan, plan), (MenuItem::GoToTask, task)];
        let mut items: Vec<MenuItem> = offered
            .into_iter()
            .filter_map(|(item, offer)| offer.then_some(item))
            .collect();
        let target = MenuTarget::Task(target);
        // The row menu greys out what runs ([`App::open_row_menu`]).
        self.add_move_items(&target, &mut items, &mut Vec::new());
        Some((target, items))
    }

    /// Run `item` of TASKS row `row`'s menu, on that row where it is now.
    pub(in crate::app) fn run_task_item(&mut self, item: MenuItem, row: TaskRow) {
        let Some(index) = self.task_list.rows.iter().position(|listed| *listed == row) else {
            return;
        };
        self.task_list.select(index);
        match item {
            MenuItem::OpenPlan => self.open_selected_row_plan(),
            MenuItem::GoToTask => self.jump_to_todo_task(),
            MenuItem::Stop => self.stop_moving_item(&MenuTarget::Task(row)),
            _ => {}
        }
    }

    /// Clicking a row's fold glyph folds or opens what is under it;
    /// clicking anywhere else on a row opens it.
    pub(in crate::app) fn click_task_row(&mut self, column: u16, row: u16) {
        let Some(index) = self.task_row_at(column, row) else {
            return;
        };
        if matches!(self.task_list.rows.get(index), Some(TaskRow::Day { .. })) {
            self.task_list.toggle_day(index);
            return;
        }
        self.task_list.select(index);
        let Some(&target) = self.task_list.rows.get(index) else {
            return;
        };
        let on_fold = target.fold().is_some()
            && self
                .areas
                .task_rows
                .is_some_and(|rows| on_row_icon(column, rows.x, target.depth()));
        if on_fold {
            self.task_list.toggle_selected();
        } else {
            self.open_selected_task_row();
        }
    }

    /// The row at (`column`, `row`) on screen, a day's header too;
    /// `None` off the rows.
    pub(in crate::app) fn task_row_at(&self, column: u16, row: u16) -> Option<usize> {
        let rows = self
            .areas
            .task_rows
            .filter(|&rows| contains(Some(rows), column, row))?;
        let index = self
            .task_list
            .row_at_line(self.areas.tasks_scroll, usize::from(row - rows.y))?;
        (index < self.task_list.rows.len()).then_some(index)
    }
}
