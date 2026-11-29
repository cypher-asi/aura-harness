//! A webhook ignition's secret. The core tells it once, when it is made
//! (`WorkflowRequest::RotateWebhookSecret`), and keeps only its hash, so
//! the node's settings show it then, with a button to copy it and a
//! warning that it won't be shown again. Regenerating makes a new one and
//! the old one stops working.
//!
//! A webhook ignition the canvas sees for the first time has no secret
//! yet: one is asked for then, so it can be copied straight away.

use super::{App, OpenWorkflow, PanelLink, WebhookSecret, WorkflowPanel};
use crate::canvas::{NodeKind, Selected, Trigger};
use crate::events::{UiEvent, WorkflowRequest};
use aura_core_workflows::{Ignition, Workflow, WorkflowId};

impl App {
    /// The core made workflow `id`'s webhook secret: show it on the
    /// ignition's settings, once.
    pub(super) fn webhook_secret(&mut self, id: &str, url: String, secret: String) {
        let Some(workflow) = self.workflow.as_mut().filter(|w| w.id == id) else {
            return;
        };
        workflow.secret = Some(WebhookSecret { url, secret });
        let graph = workflow.editor.graph();
        let ignition = graph
            .nodes
            .iter()
            .position(crate::canvas::Node::is_ignition);
        workflow.editor.select(ignition.map(Selected::Node));
        workflow.panel = WorkflowPanel::Settings;
        workflow.panel_scroll = 0;
        workflow.notice = None;
    }

    /// `c` copies the webhook's secret on its settings, `g` makes a new one.
    pub(super) fn secret_key(&mut self, key: char) {
        if key == 'c' {
            self.copy_webhook_secret();
        } else {
            self.regenerate_webhook_secret();
        }
    }

    /// Do what panel link `link` does.
    pub(super) fn follow_panel_link(&mut self, link: PanelLink) {
        match link {
            PanelLink::Agent(agent) => self.open_workflow_agent(agent),
            PanelLink::CopySecret => self.copy_webhook_secret(),
            PanelLink::RegenerateSecret => self.regenerate_webhook_secret(),
        }
    }

    /// Copy the webhook's secret, as a copy button does: after the frame.
    pub(super) fn copy_webhook_secret(&mut self) {
        let secret = self.workflow.as_ref().and_then(|w| w.secret.as_ref());
        if let Some(secret) = secret.map(|s| s.secret.clone()) {
            self.select.copy_pending_text = Some(secret);
            self.select.copy_label = Some("the webhook secret".to_string());
        }
    }

    /// Ask the core for a new secret in place of the webhook's: the old one
    /// stops working.
    pub fn regenerate_webhook_secret(&mut self) {
        let Some(id) = self.workflow.as_ref().and_then(webhook_of) else {
            return;
        };
        self.try_send_event(UiEvent::WorkflowRequest(
            WorkflowRequest::RotateWebhookSecret { id },
        ));
    }

    /// `stored` arrived in place of `before`: a webhook ignition new to it
    /// gets its secret made now, to be shown.
    pub(super) fn secret_for_new_webhook(&mut self, before: Option<&Workflow>, stored: &Workflow) {
        if webhook(stored) && !before.is_some_and(webhook) && before.is_some() {
            self.try_send_event(UiEvent::WorkflowRequest(
                WorkflowRequest::RotateWebhookSecret {
                    id: stored.id.clone(),
                },
            ));
        }
    }
}

/// Whether `workflow` is started by a webhook.
fn webhook(workflow: &Workflow) -> bool {
    workflow.graph.nodes.iter().any(|node| {
        matches!(
            &node.kind,
            aura_core_workflows::NodeKind::Ignition(Ignition::Webhook { .. })
        )
    })
}

/// The id of `workflow` when its ignition is a webhook.
fn webhook_of(workflow: &OpenWorkflow) -> Option<WorkflowId> {
    let base = workflow.base.as_ref().filter(|base| webhook(base))?;
    Some(base.id.clone())
}

/// Whether the node selected on `workflow`'s canvas is a webhook ignition.
#[must_use]
pub fn webhook_selected(workflow: &OpenWorkflow) -> bool {
    let node = workflow.editor.selected_node();
    matches!(
        node.map(|node| &node.kind),
        Some(NodeKind::Ignition(Trigger::Webhook { .. }))
    )
}
