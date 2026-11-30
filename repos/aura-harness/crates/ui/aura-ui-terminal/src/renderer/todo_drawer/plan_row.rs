//! The plan row at the top of the to-do drawer: the plan the agent works
//! to, above its items, on two rows: its name, then where it stands.
//!
//! ```text
//!  ▤ Fix the footer links                            3/5
//!    plan · building
//! ```
//!
//! A click on it opens the plan over the chat. The second row says where
//! the software factory stands with it, when the factory builds it.

use super::super::hud::truncate;
use super::super::text::display_width;
use crate::events::PlanView;
use crate::Theme;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

/// The plan row's mark.
const MARK: &str = "▤";

/// The plan's two rows, each at most `room` columns wide: its mark, name
/// and progress, then `plan`, with the factory's stage when it builds it.
pub(super) fn plan_lines(plan: &PlanView, room: usize, theme: &Theme) -> [Line<'static>; 2] {
    let colors = &theme.colors;
    let (closed, total) = plan.progress();
    let count = format!("{closed}/{total}");
    let name_room = room.saturating_sub(display_width(MARK) + 1 + count.len() + 2);
    let name = truncate(&plan.name, name_room);
    let fill =
        room.saturating_sub(display_width(MARK) + 1 + display_width(&name) + count.len() + 1);
    let first = Line::from(vec![
        Span::styled(format!("{MARK} "), Style::default().fg(colors.faint)),
        Span::styled(name, crate::components::content_text(theme)),
        Span::raw(" ".repeat(fill)),
        Span::styled(count, Style::default().fg(colors.muted)),
    ]);
    let detail = match plan.stage.as_deref() {
        Some(stage) => format!("plan · {}", stage.to_lowercase()),
        None => "plan".to_string(),
    };
    let second = Line::from(vec![
        Span::raw(" ".repeat(display_width(MARK) + 1)),
        Span::styled(
            truncate(&detail, room.saturating_sub(2)),
            crate::components::list_secondary(theme),
        ),
    ]);
    [first, second]
}
