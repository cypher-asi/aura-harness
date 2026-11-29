//! The pointer and the keys over an open workflow: its canvas, which the
//! editor takes, and its right-hand panel.

use super::{App, WorkflowPanel};
use crate::app::wheel_views::wheeled;
use crate::app::{contains, PanelFocus};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

impl App {
    /// The pointer over an open workflow's canvas or panel. Returns
    /// whether it took the event.
    pub(crate) fn workflow_mouse(&mut self, mouse: MouseEvent) -> bool {
        let (column, row) = (mouse.column, mouse.row);
        let over_panel = contains(self.areas.sandbox, column, row);
        // The terminal zooms through its levels; a front end that draws
        // the canvas itself zooms smoothly.
        let levels = !self.host_canvas();
        let Some(workflow) = self.workflow.as_mut() else {
            return false;
        };
        let area = workflow.editor.view.area;
        let on_canvas = contains(Some(area), column, row);
        let held = workflow.editor.gesture().is_some();
        if over_panel && !held {
            return self.workflow_panel_mouse(mouse);
        }
        if !on_canvas && !held {
            return false;
        }
        let editor = &mut workflow.editor;
        match mouse.kind {
            MouseEventKind::Moved => editor.point(column, row),
            MouseEventKind::Down(MouseButton::Left) => {
                self.focus = PanelFocus::Chat;
                editor.press(column, row);
            }
            MouseEventKind::Drag(MouseButton::Left) => editor.drag(column, row),
            MouseEventKind::Up(MouseButton::Left) => editor.release(column, row),
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let up = mouse.kind == MouseEventKind::ScrollUp;
                let zoom = mouse.modifiers.contains(KeyModifiers::CONTROL);
                let sideways = mouse.modifiers.contains(KeyModifiers::SHIFT);
                editor.wheel((column, row), up, (zoom, sideways, levels));
            }
            _ => {}
        }
        workflow.follow_selection();
        self.save_workflow_edits();
        true
    }

    /// The pointer over the workflow's panel: a run opens its log, an
    /// agent's link opens its chat; the wheel scrolls, never selecting.
    fn workflow_panel_mouse(&mut self, mouse: MouseEvent) -> bool {
        let (column, row) = (mouse.column, mouse.row);
        let Some(workflow) = self.workflow.as_mut() else {
            return false;
        };
        match mouse.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let delta = if mouse.kind == MouseEventKind::ScrollUp {
                    -3
                } else {
                    3
                };
                workflow.panel_scroll = wheeled(workflow.panel_scroll, delta);
            }
            MouseEventKind::Down(MouseButton::Left) => {
                self.focus = PanelFocus::Sandbox;
                let link = workflow
                    .links
                    .iter()
                    .find(|(at, _)| contains(Some(*at), column, row));
                if let Some((_, agent)) = link.cloned() {
                    self.open_workflow_agent(agent);
                    return true;
                }
                let Some(rows) = workflow
                    .panel_rows
                    .filter(|r| contains(Some(*r), column, row))
                else {
                    return true;
                };
                if workflow.panel == WorkflowPanel::History {
                    let run = workflow.panel_scroll + usize::from(row - rows.y) / 2;
                    if run < workflow.runs.len() {
                        self.open_run_log(run);
                    }
                }
            }
            _ => {}
        }
        true
    }

    /// A key while a workflow is open and the chat column or its panel has
    /// the focus. Returns whether it took the key.
    pub(crate) fn workflow_key(&mut self, key: KeyEvent) -> bool {
        let focus = self.focus;
        let Some(workflow) = self.workflow.as_mut() else {
            return false;
        };
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let editor = &mut workflow.editor;
        match (key.code, focus) {
            (KeyCode::Esc, _) if workflow.panel != WorkflowPanel::History => {
                workflow.panel = WorkflowPanel::History;
                workflow.panel_scroll = 0;
            }
            (KeyCode::Esc, _) => self.close_workflow_graph(),
            (KeyCode::Up | KeyCode::Down, PanelFocus::Sandbox) => {
                let last = workflow.runs.len().saturating_sub(1);
                let at = workflow.selected_run;
                workflow.selected_run = if key.code == KeyCode::Up {
                    at.saturating_sub(1)
                } else {
                    (at + 1).min(last)
                };
            }
            (KeyCode::Enter, PanelFocus::Sandbox) if !workflow.runs.is_empty() => {
                let run = workflow.selected_run;
                self.open_run_log(run);
            }
            (KeyCode::Delete | KeyCode::Backspace, PanelFocus::Chat) => {
                let _ = editor.remove_selected();
                workflow.follow_selection();
            }
            (KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down, PanelFocus::Chat) => {
                let (dx, dy) = arrow(key.code);
                if alt {
                    editor.nudge((dx, dy));
                } else {
                    #[allow(clippy::cast_precision_loss)]
                    editor.view.pan_by((dx as f32 * 4.0, dy as f32 * 2.0));
                    editor.view.clamp(editor.index().bounds());
                }
            }
            (KeyCode::Char(c @ ('+' | '=' | '-')), PanelFocus::Chat) => {
                let to = editor.view.next_level(c != '-');
                editor.view.zoom = to;
                editor.view.clamp(editor.index().bounds());
            }
            _ => return false,
        }
        self.save_workflow_edits();
        true
    }

    /// Show run `run`'s log, asking the core for its steps if they haven't
    /// come yet.
    fn open_run_log(&mut self, run: usize) {
        let Some(workflow) = self.workflow.as_mut() else {
            return;
        };
        workflow.selected_run = run;
        workflow.panel = WorkflowPanel::Log { run };
        workflow.panel_scroll = 0;
        let wanted = workflow
            .runs
            .get(run)
            .filter(|r| r.needs_log() && workflow.base.is_some());
        if let Some(id) = wanted.map(|r| r.id.clone()) {
            self.request_run_log(&id);
        }
    }
}

/// The direction an arrow key points, in canvas cells.
const fn arrow(code: KeyCode) -> (i32, i32) {
    match code {
        KeyCode::Left => (-1, 0),
        KeyCode::Right => (1, 0),
        KeyCode::Up => (0, -1),
        _ => (0, 1),
    }
}
