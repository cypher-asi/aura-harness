//! NODE: the settings of the node selected on the canvas, as an [`Info`]
//! document, and a webhook ignition's URL and secret under them.
//!
//! ```text
//!   NODE  rust-engineer
//!   Kind        agent
//!   Agent       rust-engineer
//!   Prompt      review the open PRs
//!   WEBHOOK
//!   URL         http://127.0.0.1:7810/hooks/hook-1
//!   Secret      whsec_…
//!   Shown once: only its hash is kept. …
//!   Copy secret   Regenerate secret
//! ```
//!
//! The core tells a webhook's secret once, when it is made: it is shown
//! until the workflow closes, with a button that copies it; after that
//! only the button that makes a new one is left.

use super::{draw_document, link_hovered, DocLink};
use crate::app::workflow::webhook_selected;
use crate::app::{NodeField, OpenWorkflow, PanelLink, WorkflowTab};
use crate::canvas::term::{subtitle, title};
use crate::canvas::{duration, Node, NodeKind, Placement, Trigger};
use crate::components::{Info, Value};
use crate::renderer::chrome::Body;
use crate::renderer::side_list::render_empty;
use crate::renderer::text::display_width;
use crate::{App, Theme};
use ratatui::{layout::Rect, Frame};

/// What NODE says with no node selected.
pub(in crate::renderer) const NO_NODE: &str =
    "Select a node on the canvas to see its settings here.";

/// What the webhook secret's buttons say.
pub(in crate::renderer) const COPY_SECRET: &str = "Copy secret";
pub(in crate::renderer) const REGENERATE_SECRET: &str = "Regenerate secret";

/// The warning under a webhook secret shown.
pub(in crate::renderer) const SHOWN_ONCE: &str =
    "Shown once: only its hash is kept. Copy it now; it can't be shown again.";

/// Columns of the facts' labels.
const LABELS: usize = 11;

/// What a fact's text is indented by.
const INDENT: usize = 2;

/// The link under an agent's prompt that edits it.
pub(in crate::renderer) const EDIT_PROMPT: &str = "Edit prompt";

/// Draw the selected node's settings into `inner`, the body below the tab
/// bar of the panel bordered by `area`.
pub(super) fn render_node(
    frame: &mut Frame,
    (area, inner): (Rect, Rect),
    app: &mut App,
    theme: &Theme,
) {
    let selected = app
        .open_workflow_state()
        .is_some_and(|workflow| workflow.editor.selected_node().is_some());
    if !selected {
        render_empty(frame, inner, NO_NODE, theme);
        return;
    }
    let body = Body::document(app, area, inner);
    let Some(workflow) = app.open_workflow_state() else {
        return;
    };
    let Some(node) = workflow.editor.selected_node() else {
        return;
    };
    let mut info = Info::new(body.text_width(), theme)
        .side_panel()
        .list_headings()
        .label_width(LABELS)
        .wrap_values();
    let mut links = node_facts(&mut info, node, app);
    let secret = secret_lines(&mut info, workflow, (app, links.len()));
    links.extend(secret);
    let tab = WorkflowTab::Node;
    draw_document(frame, (&body, app), (tab, info, links), theme);
}

/// The NODE section: what the node is and how it is set. What can be
/// changed is a link: a click asks for its new value (see
/// `app::workflow::settings`), or flips the placement. Returns where the
/// links are.
fn node_facts(info: &mut Info<'_>, node: &Node, app: &App) -> Vec<DocLink> {
    info.section("NODE", Some(&title(node)));
    let mut links = Vec::new();
    let mut setting = |info: &mut Info<'_>, field: NodeField, shown: &str| {
        let hovered = link_hovered(app, links.len());
        // The prompt's link sits under it, in the values' column.
        let label = if field == NodeField::Prompt {
            ""
        } else {
            field.label()
        };
        let line = info.link_fact(label, shown, hovered);
        let x = u16::try_from(INDENT + LABELS).unwrap_or(u16::MAX);
        let width = u16::try_from(display_width(shown)).unwrap_or(u16::MAX);
        links.push((line, x, width.max(1), PanelLink::Setting(field)));
    };
    match &node.kind {
        NodeKind::Ignition(trigger) => {
            info.fact("Kind", "ignition", Value::Plain);
            info.fact("Trigger", trigger.label(), Value::Plain);
            if let Trigger::Schedule { cron } = trigger {
                setting(info, NodeField::Schedule, cron);
            } else {
                info.fact(setting_label(trigger), trigger.setting(), Value::Plain);
            }
        }
        NodeKind::Agent(step) => {
            info.fact("Kind", "agent", Value::Plain);
            setting(info, NodeField::Agent, &step.definition);
            // The prompt is read whole, and edited from its own link.
            info.fact("Prompt", &step.prompt, Value::Plain);
            setting(info, NodeField::Prompt, EDIT_PROMPT);
            info.fact("Inputs", &step.inputs, Value::Plain);
            let placement = match step.placement {
                Placement::Cloud => subtitle(node),
                Placement::Local => "local".to_string(),
            };
            setting(info, NodeField::Placement, &placement);
            setting(
                info,
                NodeField::Model,
                step.model.as_deref().unwrap_or("default"),
            );
            let timeout = step
                .timeout_s
                .map_or_else(|| "none".to_string(), |s| duration(u64::from(s)));
            setting(info, NodeField::Timeout, &timeout);
        }
    }
    links
}

/// A webhook ignition's secret, under its settings: the URL and the
/// secret, the warning and the copy button while the core's one telling
/// of it is at hand, and always the button that makes a new one. Returns
/// where the buttons are.
fn secret_lines(
    info: &mut Info<'_>,
    workflow: &OpenWorkflow,
    (app, before): (&App, usize),
) -> Vec<DocLink> {
    if !webhook_selected(workflow) {
        return Vec::new();
    }
    info.section("WEBHOOK", None);
    let mut buttons = Vec::new();
    match &workflow.secret {
        Some(secret) => {
            info.fact("URL", &secret.url, Value::Plain);
            info.fact("Secret", &secret.secret, Value::Plain);
            info.text(SHOWN_ONCE, Value::Flag);
            buttons.push((COPY_SECRET, PanelLink::CopySecret));
        }
        None => info.text("Its secret was shown once, when it was made.", Value::Quiet),
    }
    buttons.push((REGENERATE_SECRET, PanelLink::RegenerateSecret));
    let labels: Vec<(&str, bool)> = (buttons.iter().enumerate())
        .map(|(index, (label, _))| (*label, link_hovered(app, before + index)))
        .collect();
    let spots = info.buttons(&labels);
    spots
        .into_iter()
        .zip(buttons)
        .map(|((line, x, width), (_, link))| (line, x, width, link))
        .collect()
}

/// The label of a trigger's setting.
const fn setting_label(trigger: &Trigger) -> &'static str {
    match trigger {
        Trigger::Schedule { .. } => "Schedule",
        Trigger::Webhook { .. } => "Path",
        Trigger::Event { .. } => "Stream",
        Trigger::Manual => "Starts",
    }
}
