//! The open workflow canvas's right-click menus, on the app's one context
//! menu (`app/context_menu`), so they look, open, close and take keys as
//! every other menu does:
//!
//! - On the empty canvas: "Add agent", whose submenu lists the permanent
//!   agents a node can be; picking one puts a node of it with its corner
//!   on the cell clicked. Shown disabled while there are none.
//! - On a node: Edit (its settings in the right panel), Duplicate (not on
//!   the ignition), Disconnect (only with edges) and Delete (not on the
//!   ignition).
//! - On an edge: Delete.
//!
//! The press selects what it is on, as a left press would, so the canvas
//! shows what the menu is about. The menu keeps ids, not indexes.

use super::App;
use crate::app::context_menu::MenuItem;
use crate::app::{ContextMenu, MenuTarget};
use crate::canvas::{Edge, Hit, Selected};
use ratatui::layout::Position;

impl MenuTarget {
    /// Whether the menu is on the workflow canvas.
    pub(crate) const fn is_canvas(&self) -> bool {
        matches!(
            self,
            Self::Canvas { .. } | Self::CanvasNode(_) | Self::CanvasEdge { .. }
        )
    }
}

impl App {
    /// The permanent agents a node can be: those the core named with the
    /// workflow, else those the app knows that a node can run (not the
    /// programmed ones).
    pub(crate) fn canvas_definitions(&self) -> Vec<String> {
        let named = self
            .workflow
            .as_ref()
            .map(|w| w.tools.definitions.clone())
            .unwrap_or_default();
        if !named.is_empty() {
            return named;
        }
        self.definitions()
            .iter()
            .filter(|d| d.programmed.is_none())
            .map(|d| d.name.clone())
            .collect()
    }

    /// A right press at screen cell `(column, row)` of the canvas: select
    /// what is there and open its menu. Returns whether one opened.
    pub(super) fn open_canvas_menu(&mut self, column: u16, row: u16) -> bool {
        let definitions = self.canvas_definitions().len();
        let Some(workflow) = self.workflow.as_mut() else {
            return false;
        };
        let editor = &mut workflow.editor;
        let Some(at) = editor.view.canvas_at(column, row) else {
            return false;
        };
        let graph = editor.graph();
        let (target, items, disabled) = match editor.index().hit(at) {
            Some(Hit::Node(n) | Hit::Port(n) | Hit::InPort(n)) => {
                let node = &graph.nodes[n];
                let ignition = node.is_ignition();
                let joined = !graph.edges_of(&node.id).is_empty();
                let mut items = vec![MenuItem::Edit, MenuItem::Duplicate];
                items.retain(|&item| item != MenuItem::Duplicate || !ignition);
                items.extend([MenuItem::Disconnect, MenuItem::Delete]);
                let disabled = [
                    (MenuItem::Disconnect, !joined),
                    (MenuItem::Delete, ignition),
                ];
                let target = MenuTarget::CanvasNode(node.id.clone());
                editor.select(Some(Selected::Node(n)));
                (target, items, off(&disabled))
            }
            Some(Hit::Edge(e)) => {
                let edge = &graph.edges[e];
                let target = MenuTarget::CanvasEdge {
                    from: edge.from.clone(),
                    to: edge.to.clone(),
                };
                editor.select(Some(Selected::Edge(e)));
                (target, vec![MenuItem::Delete], Vec::new())
            }
            None => {
                let disabled = off(&[(MenuItem::AddNode, definitions == 0)]);
                (MenuTarget::Canvas { at }, vec![MenuItem::AddNode], disabled)
            }
        };
        workflow.follow_selection();
        self.hover = None;
        let anchor = Position::new(column, row);
        self.context_menu = Some(ContextMenu::new(target, items, anchor).with_disabled(disabled));
        self.ticks.redraw = true;
        true
    }

    /// Put a node of permanent agent `definition` with its corner at
    /// canvas cell `at`, select it and save.
    pub(crate) fn add_canvas_agent(&mut self, definition: &str, at: (u16, u16)) {
        let Some(workflow) = self.workflow.as_mut() else {
            return;
        };
        if workflow.editor.add_agent_at(definition, at).is_ok() {
            workflow.follow_selection();
        }
        self.save_workflow_edits();
    }

    /// Run `item` of a canvas menu opened on `target`, then save.
    pub(crate) fn run_canvas_item(&mut self, item: MenuItem, target: &MenuTarget) {
        let Some(workflow) = self.workflow.as_mut() else {
            return;
        };
        let editor = &mut workflow.editor;
        match (target, item) {
            (MenuTarget::CanvasNode(id), MenuItem::Edit) => {
                let index = editor.graph().index_of(id);
                editor.select(index.map(Selected::Node));
            }
            (MenuTarget::CanvasNode(id), MenuItem::Duplicate) => {
                let _ = editor.duplicate(id);
            }
            (MenuTarget::CanvasNode(id), MenuItem::Disconnect) => {
                let _ = editor.disconnect_node(id);
            }
            (MenuTarget::CanvasNode(id), MenuItem::Delete) => {
                let _ = editor.remove_node(id);
            }
            (MenuTarget::CanvasEdge { from, to }, MenuItem::Delete) => {
                let edge = Edge {
                    from: from.clone(),
                    to: to.clone(),
                };
                let _ = editor.remove_edge(&edge);
            }
            _ => {}
        }
        workflow.follow_selection();
        if matches!((target, item), (MenuTarget::CanvasNode(_), MenuItem::Edit)) {
            // Its settings, to edit, whatever the panel showed.
            self.show_workflow_tab(super::WorkflowTab::Node);
        }
        self.save_workflow_edits();
        self.ticks.redraw = true;
    }
}

/// The items of `offers` that are off.
fn off(offers: &[(MenuItem, bool)]) -> Vec<MenuItem> {
    offers
        .iter()
        .filter(|(_, off)| *off)
        .map(|&(item, _)| item)
        .collect()
}
