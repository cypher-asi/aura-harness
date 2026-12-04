//! The actions on a queued entry's first row, while it is under the
//! pointer or selected: `→ Send Now`, `✎` (messages only) and `✕`, at the
//! row's right end, and where each went for the mouse.

use super::RowLook;
use crate::app::queue_panel::QueuePart;
use crate::components::{Button, ButtonContent};
use crate::design::ButtonSize;
use crate::{Icon, Theme};
use ratatui::{layout::Rect, style::Style, text::Span};

/// The send-now action's button.
pub(super) fn send_now() -> Button {
    Button::new(
        ButtonContent::IconLabel(Icon::Send, "Send Now".to_owned()),
        ButtonSize::Small,
    )
}

/// The edit and remove actions' button.
fn icon_action(icon: Icon) -> Button {
    Button::new(ButtonContent::Icon(icon), ButtonSize::Small)
}

/// Columns the send-now button takes: `→ Send Now` and its padding.
const SEND_WIDTH: u16 = 12;
/// Columns the edit and remove buttons each take: the icon and its
/// padding, hosted or not.
const ICON_ACTION_WIDTH: u16 = 3;
/// Columns from the send-now button's start to the row's end: it, the
/// edit and remove buttons, and the row's inset.
pub(super) const ACTIONS_WIDTH: u16 = SEND_WIDTH + 2 * ICON_ACTION_WIDTH + 1;
/// Where the send-now, edit and remove buttons of `row` go, when drawn.
pub(super) fn action_rects(
    row: Rect,
    show_actions: bool,
    editable: bool,
) -> (Option<Rect>, Option<Rect>, Option<Rect>) {
    let right = row.x + row.width;
    let remove = right - 1 - ICON_ACTION_WIDTH;
    let edit = remove - ICON_ACTION_WIDTH;
    (
        show_actions.then(|| Rect {
            x: right - ACTIONS_WIDTH,
            width: SEND_WIDTH,
            ..row
        }),
        (show_actions && editable).then_some(Rect {
            x: edit,
            width: ICON_ACTION_WIDTH,
            ..row
        }),
        show_actions.then_some(Rect {
            x: remove,
            width: ICON_ACTION_WIDTH,
            ..row
        }),
    )
}

/// The send-now, edit and remove buttons after the row's text, a blank
/// before them; a row that can't be edited leaves the edit button's
/// columns blank.
pub(super) fn action_spans(
    look: RowLook,
    base: Style,
    editable: bool,
    theme: &Theme,
) -> [Span<'static>; 4] {
    let action = |button: Button, part: QueuePart| {
        let hovered = look.hovered_part == Some(part);
        let mut span = button.with_hover(hovered).span(theme, look.icons, base);
        if look.selected && !hovered {
            span.style = span.style.fg(theme.colors.on_selection);
        }
        span
    };
    let edit = if editable {
        action(icon_action(Icon::Edit), QueuePart::Edit)
    } else {
        Span::styled(" ".repeat(usize::from(ICON_ACTION_WIDTH)), base)
    };
    [
        Span::styled(" ", base),
        action(send_now(), QueuePart::SendNow),
        edit,
        action(icon_action(Icon::Close), QueuePart::Remove),
    ]
}
