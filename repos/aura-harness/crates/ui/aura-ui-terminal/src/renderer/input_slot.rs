//! Where the input box sat in the Chat column this frame
//! ([`crate::app::InputSlot`]), from the column's rows.

use crate::app::InputSlot;
use crate::App;
use ratatui::layout::Rect;

/// The input box's rows in Home's Chat `column` (its rows from
/// `chat_column_rows`), the chat panel's `body` being the area under its
/// header bar; `None` where Home's chat column is not drawn.
pub(super) fn input_slot(app: &App, column: &[Rect; 7], body: Rect) -> Option<InputSlot> {
    if !app.shell_app().is_home() || app.open_workflow_state().is_some() {
        return None;
    }
    let [chat, .., input, footer] = *column;
    let bottom = footer.y.checked_sub(1)?;
    let rule = if app.terminal_inline() || input.height == 0 {
        None
    } else {
        input.y.checked_sub(1)
    };
    Some(InputSlot {
        x: chat.x,
        width: chat.width,
        body: body.y.saturating_add(1),
        rule,
        bottom,
    })
}
