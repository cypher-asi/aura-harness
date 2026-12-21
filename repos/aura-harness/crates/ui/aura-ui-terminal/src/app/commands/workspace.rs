//! The active agent's workspace: its sandbox tree, files opened in the
//! editor, plans and tasks.

use crate::app::App;
use crate::events::{PlanView, UiCommand};
use std::path::PathBuf;

impl App {
    /// Apply a command about the agent's workspace; any other comes back.
    pub(super) fn workspace_ui_command(&mut self, cmd: UiCommand) -> Option<UiCommand> {
        match cmd {
            UiCommand::SetSandboxRoot(root) => self.set_sandbox_root(root),
            UiCommand::SetShellDir(dir) => {
                self.shell_prompt = crate::app::shell_prompt::for_dir(&dir);
                self.ticks.redraw = true;
            }
            UiCommand::SetSandboxRemote(root) => self.set_sandbox_remote(root),
            UiCommand::SandboxListing { dir, entries } => self.set_sandbox_listing(dir, entries),
            UiCommand::SandboxFile { path, text } => self.show_sandbox_file(&path, text),
            UiCommand::AgentFile(answer) => self.show_agent_file(answer),
            UiCommand::MediaFetched(fetched) => self.show_fetched_media(fetched),
            UiCommand::OpenEditor(path) => self.pending.editor_request = Some(path),
            UiCommand::SetPlan(plan) => self.cmd_set_plan(plan),
            UiCommand::SetPlans(plans) => {
                for plan in &plans {
                    self.follow_listed_steps(plan);
                }
                self.task_list.set_plans(plans);
            }
            UiCommand::SetTasks(tasks) => self.task_list.set_tasks(tasks),
            UiCommand::UpsertTask(task) => self.task_list.upsert(task),
            UiCommand::UpsertPlan(plan) => {
                self.follow_listed_steps(&plan);
                self.task_list.upsert_plan(plan);
            }
            other => return Some(other),
        }
        None
    }

    /// Chat cards prefer the strip over the drawer. Keep its steps current
    /// without dropping strip-only metadata such as the factory stage.
    fn follow_listed_steps(&mut self, plan: &PlanView) {
        self.follow_open_plan(plan);
        if let Some(active) = self
            .account
            .active_plan
            .as_mut()
            .filter(|p| p.path == plan.path)
        {
            if active.todos != plan.todos {
                active.todos.clone_from(&plan.todos);
                active.step = plan.step;
                self.note_plan();
            }
        }
    }

    /// Point the Sandbox tree at `root`. A tree held for it already, as
    /// when its agent comes back on screen, keeps its opened folders,
    /// highlight and scroll, and is read again on the next tick to show
    /// what changed while it was away. A stand-in (see `files_tree`)
    /// moves its folders, highlight and scroll to `root`, read at once.
    fn set_sandbox_root(&mut self, root: PathBuf) {
        let stand_in = self.sandbox.is_stand_in();
        if !stand_in && !self.sandbox.is_remote() && self.sandbox.root() == Some(root.as_path()) {
            self.ticks.sandbox_stale = true;
            return;
        }
        self.sandbox.set_root(root);
        self.restart_files_wait();
        if !stand_in {
            self.side.sandbox_scroll = 0;
        }
    }

    /// Re-read the sandbox tree on the next tick, so files the agent
    /// writes show up.
    pub(super) fn refresh_sandbox(&mut self) {
        self.ticks.sandbox_stale = true;
    }

    /// Show `plan` as the one being worked on. The side panel stays on
    /// the tab the user has open; an open document of it follows its todos.
    fn cmd_set_plan(&mut self, plan: Option<PlanView>) {
        if let Some(plan) = &plan {
            self.follow_open_plan(plan);
        }
        self.task_list.set_current_plan(plan.as_ref());
        self.account.active_plan = plan;
        self.note_plan();
    }
}
