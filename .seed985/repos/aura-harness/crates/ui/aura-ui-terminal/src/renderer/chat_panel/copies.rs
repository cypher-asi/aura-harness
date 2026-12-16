//! The chat's copy buttons as they stand this frame.
//!
//! A code block's and a boot console's copy button is drawn at rest into
//! the cached chat lines (`components::CODE_COPY`). Its other states
//! change from frame to frame without the block changing, so they are
//! painted over its cells here: lit under the pointer, and `✓  Copied` in
//! the accent for `COPIED_FLASH` after a click, keyed in the copy-button
//! registry by the chat line it sits on (`CopyKey::ChatCode`). Both
//! states take the button's columns, so nothing beside it moves.

use crate::app::{CodeCopyHit, CopyKey, HoverTarget};
use crate::components::CODE_COPY;
use crate::{App, Theme};
use aura_ui_widgets::zui_look::cell_lines;
use ratatui::{buffer::Buffer, layout::Rect, style::Style};

/// Paint the copy buttons of `hits` that are lit or just copied, those
/// on screen; `start` is the chat line at the top of `padded`.
pub(super) fn paint_code_copies(
    buffer: &mut Buffer,
    app: &App,
    hits: &[CodeCopyHit],
    (padded, start): (Rect, usize),
    theme: &Theme,
) {
    let hovered = match app.hover() {
        Some(HoverTarget::CopyCode(line)) => Some(line),
        _ => None,
    };
    let hosted = app.host_icons();
    for hit in hits {
        let copied = app.copied_recently(CopyKey::ChatCode(hit.line));
        let lit = hovered == Some(hit.line);
        if !copied && !lit {
            continue;
        }
        let Some(row) = hit
            .line
            .checked_sub(start)
            .and_then(|row| u16::try_from(row).ok())
            .filter(|row| *row < padded.height)
        else {
            continue;
        };
        let area = Rect {
            x: padded.x.saturating_add(hit.x),
            y: padded.y + row,
            width: hit.width,
            height: 1,
        }
        .intersection(padded);
        let button = CODE_COPY.with_copied(copied).with_hover(lit);
        let span = button.span(theme, hosted, Style::default());
        cell_lines::write(
            buffer,
            (area.x, area.y),
            &span.content,
            area.width,
            span.style,
        );
    }
}
