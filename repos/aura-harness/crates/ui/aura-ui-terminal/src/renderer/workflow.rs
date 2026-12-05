//! An open workflow on screen: its canvas in the chat column's body, and
//! in the right column its panel (see `workflow_panel`).

use super::chrome::render_body_block;
use super::panel_themes::PanelThemes;
use super::workflow_panel::render_workflow_panel;
use crate::canvas::term;
use crate::canvas::Node;
use crate::{App, Theme};
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::Frame;

/// Draw the open workflow: the agents panel as ever, its canvas in the
/// chat column and its panel in the whole right column, each with its
/// panel's theme. Returns where the canvas was drawn.
pub(super) fn render_workflow_screen(
    frame: &mut Frame,
    (swarm, chat, right): (Option<Rect>, Rect, Option<Rect>),
    app: &mut App,
    themes: &PanelThemes,
) -> Rect {
    let areas = crate::app::PanelAreas {
        swarm,
        chat: Some(chat),
        sandbox: right,
        ..crate::app::PanelAreas::default()
    };
    app.set_panel_areas(areas);
    if let Some(swarm) = swarm {
        super::agents::render_agents_panel(frame, swarm, app, &themes.left);
    }
    render_workflow_canvas(frame, chat, app, &themes.main);
    if let Some(right) = right {
        render_workflow_panel(frame, right, app, &themes.side);
    }
    chat
}

/// Draw the open workflow's canvas into the chat column's `area`.
/// Returns whether one is open.
pub(super) fn render_workflow_canvas(
    frame: &mut Frame,
    area: Rect,
    app: &mut App,
    theme: &Theme,
) -> bool {
    let hosted = app.host_canvas();
    let icons = app.host_icons();
    let Some(workflow) = app.open_workflow_mut() else {
        return false;
    };
    let Some(body) = render_body_block(frame, area, false, theme) else {
        return true;
    };
    workflow.editor.view.area = body;
    let bounds = workflow.editor.index().bounds();
    workflow.editor.view.clamp(bounds);
    workflow.hosted = hosted.then_some(body);
    if hosted {
        // Blank and marked: the front end draws the canvas where nothing
        // is drawn over these cells (`App::hosted_workflow`).
        let buffer = frame.buffer_mut();
        for y in body.top()..body.bottom() {
            for x in body.left()..body.right() {
                if let Some(cell) = buffer.cell_mut((x, y)) {
                    cell.reset();
                    cell.set_skip(true);
                }
            }
        }
    } else {
        let run = workflow.shown_run().cloned();
        let status = move |node: &Node| run.as_ref().and_then(|run| run.status_of(&node.id));
        term::draw(frame.buffer_mut(), &workflow.editor, &status, theme);
    }
    let bar =
        super::workflow_run_bar::render_run_bar(frame.buffer_mut(), body, workflow, theme, icons);
    if let Some(notice) = &workflow.notice {
        // On the canvas's top row, over whatever is there but the run
        // bar: it matters more.
        let style = Style::default()
            .fg(theme.colors.warning)
            .bg(theme.colors.background);
        let text = format!(" {notice} ");
        frame
            .buffer_mut()
            .set_stringn(body.x, body.y, &text, usize::from(bar - body.x), style);
    }
    true
}
