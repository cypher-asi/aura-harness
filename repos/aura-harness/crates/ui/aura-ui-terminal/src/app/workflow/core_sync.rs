//! An open workflow kept in step with the workflows core: opening one asks
//! for it and its runs, each canvas edit goes back as a save of the whole
//! graph, and what the core says comes back onto the canvas and its panel.
//!
//! # A refused save
//!
//! A save names the version it was made against. When the workflow changed
//! since (edited elsewhere), the core refuses it as stale and sends the
//! stored workflow. The canvas then shows that one, replays onto it the
//! edits it had not had saved, those that still fit, saves again, and says
//! how many it could not keep. Nothing the user did is dropped silently.

use super::{App, WorkflowGraph};
use crate::canvas::core::{core_graph, graph_of, run_of, step_of};
use crate::canvas::{Edit, RunStatus};
use crate::events::{SaveRejection, UiEvent, WorkflowDetail, WorkflowRequest, WorkflowUpdate};
use aura_core_workflows::{RunId, WorkflowId};

/// How many runs the history asks for at a time.
const HISTORY_PAGE: u16 = 50;

impl App {
    /// Open workflow `id` on the canvas, as WORKFLOWS does: ask the core
    /// for it and its runs, and show it when they come.
    pub fn open_workflow_canvas(&mut self, id: &str) {
        self.workflows.open = Some(id.to_string());
        self.request_workflow(id);
    }

    /// Make `edit` on the open workflow's canvas and save it, as a
    /// gesture would. Returns whether the canvas took it.
    pub fn edit_workflow(&mut self, edit: Edit) -> bool {
        let Some(workflow) = self.workflow.as_mut() else {
            return false;
        };
        let made = workflow.editor.edit(edit).is_ok();
        self.save_workflow_edits();
        made
    }

    /// Start a run of the open workflow now.
    pub fn run_open_workflow(&mut self) {
        let Some(id) = self.open_workflow_base().map(|base| base.id.clone()) else {
            return;
        };
        self.try_send_event(UiEvent::WorkflowRequest(WorkflowRequest::RunNow {
            id,
            payload: None,
        }));
    }

    /// The open workflow as the core last stored it.
    #[must_use]
    pub fn open_workflow_base(&self) -> Option<&aura_core_workflows::Workflow> {
        self.workflow.as_ref()?.base.as_ref()
    }

    /// Ask the core for workflow `id` to edit, and its latest runs.
    pub(crate) fn request_workflow(&mut self, id: &str) {
        let Ok(id) = WorkflowId::new(id) else {
            return;
        };
        self.try_send_event(UiEvent::WorkflowRequest(WorkflowRequest::Open(id.clone())));
        self.try_send_event(UiEvent::WorkflowRequest(WorkflowRequest::History {
            id,
            before: None,
            limit: HISTORY_PAGE,
        }));
    }

    /// Ask the core for run `run`'s steps.
    pub(super) fn request_run_log(&mut self, run: &str) {
        if let Ok(run) = RunId::new(run) {
            self.try_send_event(UiEvent::WorkflowRequest(WorkflowRequest::RunLog(run)));
        }
    }

    /// Save the edits the canvas made since last asked, when the open
    /// workflow came from the core: the whole graph, against the version
    /// it was opened at.
    pub(super) fn save_workflow_edits(&mut self) {
        let Some(workflow) = self.workflow.as_mut() else {
            return;
        };
        let Some(base) = workflow.base.as_ref() else {
            return;
        };
        let edits = workflow.editor.take_edits();
        if edits.is_empty() {
            return;
        }
        workflow.unsaved.extend(edits);
        let graph = core_graph(workflow.editor.graph(), &base.graph);
        let (id, base_version) = (base.id.clone(), base.version);
        match graph {
            Ok(graph) => {
                self.try_send_event(UiEvent::WorkflowRequest(WorkflowRequest::SaveGraph {
                    id,
                    base_version,
                    graph,
                }));
            }
            Err(error) => workflow.notice = Some(format!("Not saved: {error}")),
        }
    }

    /// What the core says about workflows.
    pub(crate) fn workflow_update(&mut self, update: WorkflowUpdate) {
        match update {
            WorkflowUpdate::SetWorkflow(detail) => self.set_workflow_detail(*detail),
            WorkflowUpdate::Saved { id, version } => {
                if let Some(workflow) = self.workflow_named(id.as_str()) {
                    if let Some(base) = workflow.base.as_mut() {
                        base.version = version;
                    }
                    workflow.unsaved.clear();
                    workflow.notice = None;
                }
            }
            WorkflowUpdate::SaveRejected { id, reason, .. } => self.save_rejected(&id, reason),
            WorkflowUpdate::ActionFailed { id, message } => {
                let open = match id {
                    Some(id) => self.workflow_named(id.as_str()),
                    None => self.workflow.as_mut(),
                };
                match open {
                    Some(workflow) => {
                        super::run_bar::start_refused(workflow);
                        workflow.notice = Some(message);
                    }
                    // Not open on the canvas yet: the WORKFLOWS tab says it.
                    None => self.show_workflow_notice(Err(message)),
                }
            }
            WorkflowUpdate::SetHistory { .. }
            | WorkflowUpdate::RunChanged(_)
            | WorkflowUpdate::SetRunLog(_)
            | WorkflowUpdate::StepChanged { .. } => self.run_update(update),
            WorkflowUpdate::SetList(list) => self.set_workflow_summaries(&list),
            WorkflowUpdate::Created { id } => self.workflow_created(id.as_str()),
            WorkflowUpdate::WebhookSecret { id, url, secret } => {
                self.webhook_secret(id.as_str(), url, secret);
            }
        }
        self.ticks.redraw = true;
    }

    /// What the core says of the open workflow's runs and their steps.
    fn run_update(&mut self, update: WorkflowUpdate) {
        match update {
            WorkflowUpdate::SetHistory { id, runs } => {
                if let Some(workflow) = self.workflow_named(id.as_str()) {
                    workflow.runs = runs.iter().map(run_of).collect();
                    workflow.selected_run = workflow.selected_run.min(runs.len().saturating_sub(1));
                }
            }
            WorkflowUpdate::RunChanged(summary) => {
                let running = summary.status == aura_core_workflows::RunStatus::Running;
                self.mark_workflow_running(summary.workflow_id.as_str(), running);
                if let Some(workflow) = self.workflow_named(summary.workflow_id.as_str()) {
                    let run = run_of(&summary);
                    let fresh = match workflow.runs.iter_mut().find(|r| r.id == run.id) {
                        Some(known) => {
                            known.status = run.status;
                            known.ended_ms = run.ended_ms;
                            false
                        }
                        None => {
                            workflow.runs.insert(0, run);
                            true
                        }
                    };
                    super::run_bar::run_arrived(workflow, fresh);
                }
            }
            WorkflowUpdate::SetRunLog(log) => {
                let steps = log.steps.iter().map(step_of).collect();
                if let Some(run) = self.open_run(log.run.run_id.as_str()) {
                    run.steps = steps;
                }
            }
            WorkflowUpdate::StepChanged { run_id, step } => {
                let step = step_of(&step);
                if let Some(run) = self.open_run(run_id.as_str()) {
                    match run.steps.iter_mut().find(|s| s.node == step.node) {
                        Some(known) => *known = step,
                        None => run.steps.push(step),
                    }
                }
            }
            _ => {}
        }
    }

    /// The core's workflow `detail` arrived: open it when the WORKFLOWS
    /// list has it open or its canvas is already up, replaying onto it
    /// the edits not yet saved.
    fn set_workflow_detail(&mut self, detail: WorkflowDetail) {
        let workflow = detail.workflow;
        let id = workflow.id.as_str().to_string();
        let wanted = self.workflows.open.as_deref() == Some(id.as_str())
            || self.workflow.as_ref().is_some_and(|w| w.id == id);
        if !wanted {
            return;
        }
        let kept = self.workflow.take().filter(|w| w.id == id);
        self.secret_for_new_webhook(kept.as_ref().and_then(|k| k.base.as_ref()), &workflow);
        self.open_workflow_graph(WorkflowGraph {
            id: id.clone(),
            name: workflow.name.clone(),
            graph: graph_of(&workflow.graph),
            runs: Vec::new(),
        });
        let Some(open) = self.workflow.as_mut() else {
            return;
        };
        open.base = Some(workflow);
        open.tools.definitions = detail.definitions;
        let Some(kept) = kept else {
            return;
        };
        open.tools.run_bar = kept.tools.run_bar;
        open.runs = kept.runs;
        open.secret = kept.secret;
        open.selected_run = kept.selected_run;
        open.editor.view = kept.editor.view;
        if kept.unsaved.is_empty() {
            return;
        }
        let tried = kept.unsaved.len();
        let lost = kept
            .unsaved
            .into_iter()
            .filter(|edit| open.editor.edit(edit.clone()).is_err())
            .count();
        open.notice = Some(match lost {
            0 => "Changed elsewhere since you opened it: your edits are kept on the newer version".to_string(),
            n => format!("Changed elsewhere since you opened it: {n} of your {tried} edits no longer fit and were dropped"),
        });
        self.save_workflow_edits();
    }

    /// The core refused a save of workflow `id`, `reason`.
    fn save_rejected(&mut self, id: &WorkflowId, reason: SaveRejection) {
        let Some(workflow) = self.workflow_named(id.as_str()) else {
            return;
        };
        workflow.notice = Some(match reason {
            // The stored version follows (`SetWorkflow`), and the edits
            // are replayed onto it.
            SaveRejection::Stale => "Changed elsewhere since you opened it: reloading".to_string(),
            SaveRejection::Missing => {
                "This workflow was deleted: your edits are not saved".to_string()
            }
        });
    }

    fn workflow_named(&mut self, id: &str) -> Option<&mut super::OpenWorkflow> {
        self.workflow.as_mut().filter(|w| w.id == id)
    }

    fn open_run(&mut self, run: &str) -> Option<&mut crate::canvas::Run> {
        self.workflow
            .as_mut()?
            .runs
            .iter_mut()
            .find(|r| r.id == run)
    }
}

impl crate::canvas::Run {
    /// Whether its steps have still to be asked for.
    #[must_use]
    pub(crate) fn needs_log(&self) -> bool {
        self.steps.is_empty() && self.status != RunStatus::Pending
    }
}
