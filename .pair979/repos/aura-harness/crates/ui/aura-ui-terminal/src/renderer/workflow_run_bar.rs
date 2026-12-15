//! The open workflow's run bar, at the right end of the canvas's top row,
//! over the canvas: how the newest run stands, as its status icon and a
//! word in the status's color, then the Run button, or Stop while a run
//! is going. Both are the design system's components: an [`IconView`]
//! and a Small [`Button`] with an icon and a label.
//!
//! ```text
//!                                    ◐ Running  ■··Stop
//! ```
//!
//! The bar is drawn on the theme's background, so a front end that draws
//! the canvas itself leaves those cells to the grid and the bar sits over
//! the canvas as the menus do.

use crate::app::OpenWorkflow;
use crate::components::{Button, ButtonContent, IconView};
use crate::design::{ButtonSize, IconSize, BUTTON_GAP, ICON_GAP, ROW_INSET};
use crate::Theme;
use aura_ui::icon::Icon;
use aura_ui_widgets::zui_look::lines;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

/// The run bar's button for `workflow`: Stop while its newest run is
/// going, else Run.
fn button(workflow: &OpenWorkflow) -> Button {
    let (icon, label) = if workflow.going_run().is_some() {
        (Icon::Stop, "Stop")
    } else {
        (Icon::Play, "Run")
    };
    Button::new(
        ButtonContent::IconLabel(icon, label.to_string()),
        ButtonSize::Small,
    )
    .with_hover(workflow.tools.run_bar.hovered)
}

/// Draw `workflow`'s run bar at the right of `body`'s top row, the
/// icons the front end's when `hosted`, and record where its button
/// went. Returns the column the bar starts at, `body.right()` when there
/// is no room for it.
pub(super) fn render_run_bar(
    buf: &mut Buffer,
    body: Rect,
    workflow: &mut OpenWorkflow,
    theme: &Theme,
    hosted: bool,
) -> u16 {
    workflow.tools.run_bar.button = None;
    let fill = Style::default().bg(theme.colors.background);
    let mut spans = vec![Span::styled(" ".repeat(ROW_INSET), fill)];
    if let Some(state) = workflow.run_state() {
        let color = state.color(theme);
        spans.push(IconView::new(state.icon(), IconSize::Small, color).span(hosted, fill));
        spans.push(Span::styled(" ".repeat(ICON_GAP), fill));
        spans.push(Span::styled(state.label(), fill.fg(color)));
        spans.push(Span::styled(" ".repeat(BUTTON_GAP), fill));
    }
    let button = button(workflow);
    let before: usize = spans.iter().map(|s| s.content.width()).sum();
    spans.push(button.span(theme, hosted, fill));
    spans.push(Span::styled(" ".repeat(ROW_INSET), fill));
    let line = Line::from(spans);
    let Ok(width) = u16::try_from(line.width()) else {
        return body.right();
    };
    if width > body.width || body.height == 0 {
        return body.right();
    }
    let left = body.right() - width;
    lines::draw(buf, Rect::new(left, body.y, width, 1), &[line]);
    let at = left + u16::try_from(before).unwrap_or(0);
    let columns = u16::try_from(button.width()).unwrap_or(0);
    workflow.tools.run_bar.button = Some(Rect::new(at, body.y, columns, 1));
    left
}
