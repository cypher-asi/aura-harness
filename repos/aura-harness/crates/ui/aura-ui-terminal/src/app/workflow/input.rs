//! The pointer and the keys over an open workflow: its canvas, which the
//! editor takes, and its right-hand panel.

use super::{App, WorkflowPanel};
use crate::app::wheel_views::wheeled;
use crate::app::{contains, AppState};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

impl App {
    /// The pointer over an open workflow's canvas or panel. Returns
    /// whether it took the event.
    pub(crate) fn workflow_mouse(&mut self, mouse: MouseEvent) -> bool {
        // An open menu, the canvas's own included, takes the pointer.
        if !self.workflow_on_screen() || self.context_menu.is_some() {
            return false;
        }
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
        if !held && self.canvas_tool_mouse(mouse) {
            return true;
        }
        let Some(workflow) = self.workflow.as_mut() else {
            return false;
        };
        let editor = &mut workflow.editor;
        match mouse.kind {
            MouseEventKind::Moved => editor.point(column, row),
            MouseEventKind::Down(MouseButton::Left) => editor.press(column, row),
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

    /// The pointer on the canvas's tools, before the editor: the run
    /// bar's button takes a left press and lights under the pointer, and
    /// a right press opens the canvas's menu. Returns whether one took
    /// the event.
    fn canvas_tool_mouse(&mut self, mouse: MouseEvent) -> bool {
        let (column, row) = (mouse.column, mouse.row);
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Right) => self.open_canvas_menu(column, row),
            MouseEventKind::Down(MouseButton::Left) => self.press_run_bar(column, row),
            MouseEventKind::Moved => {
                let was = self
                    .workflow
                    .as_ref()
                    .is_some_and(|w| w.tools.run_bar.hovered);
                let over = self.point_run_bar(column, row);
                self.ticks.redraw |= was != over;
                if over {
                    // The button, not the node under it, is lit.
                    if let Some(workflow) = self.workflow.as_mut() {
                        workflow.editor.point(u16::MAX, u16::MAX);
                    }
                }
                over
            }
            _ => false,
        }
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
                let link = workflow
                    .links
                    .iter()
                    .find(|(at, _)| contains(Some(*at), column, row));
                if let Some((_, link)) = link.cloned() {
                    self.follow_panel_link(link);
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

    /// A key while a workflow is on screen: Esc goes back from the panel's
    /// log or settings to the runs; with nothing typed, the canvas takes
    /// Delete and Backspace, the arrows and the zoom keys. The app has no
    /// keys of its own: Esc never closes the workflow. A prompt on the
    /// input line (a name to type, a delete to confirm) takes every key
    /// first. Returns whether it took the key.
    pub(crate) fn workflow_key(&mut self, key: KeyEvent) -> bool {
        if !self.workflow_on_screen()
            || !matches!(self.state(), AppState::Idle | AppState::Processing)
        {
            return false;
        }
        let typing = !self.input.text.is_empty();
        let Some(workflow) = self.workflow.as_mut() else {
            return false;
        };
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let editor = &mut workflow.editor;
        match key.code {
            KeyCode::Esc if workflow.panel != WorkflowPanel::History => {
                workflow.panel = WorkflowPanel::History;
                workflow.panel_scroll = 0;
            }
            _ if typing => return false,
            KeyCode::Delete | KeyCode::Backspace => {
                let _ = editor.remove_selected();
                workflow.follow_selection();
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down => {
                let (dx, dy) = arrow(key.code);
                if alt {
                    editor.nudge((dx, dy));
                } else {
                    #[allow(clippy::cast_precision_loss)]
                    editor.view.pan_by((dx as f32 * 4.0, dy as f32 * 2.0));
                    editor.view.clamp(editor.index().bounds());
                }
            }
            KeyCode::Char(c @ ('+' | '=' | '-')) => {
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
