//! The card of what fills the context, above the ring at the right end
//! of the footer while the pointer is on it: how full the window is, the
//! CONTEXT panel's stacked bar and a row per part. A click on the ring
//! opens the panel itself. A front end that draws the ring itself draws
//! this card too, so none of it is written into the grid.
//!
//! ```text
//!           ┌ CONTEXT ───────────────────────────────┐
//!           │ 25% full           50.0k / 200k tokens │
//!           │ ██████████░░░░░░░░░░░░░░░░░░░░░░░░░░░░ │
//!           │ █ System prompt                   3.0k │
//!           │ █ Tools                           8.0k │
//!           │ █ Messages                       37.5k │
//!           └───────────────────── click for details ┘
//!                             ● Ready  💻 local  ◔ 25%
//! ```
//!
//! Free space has no row; the bar shows it. On a short Chat column the
//! part rows go from the end, and without room for the share and the bar
//! there is no card.

use super::input::alarm_color;
use super::modals::{bar, cell};
use super::text::display_width;
use crate::app::format::format_tokens;
use crate::app::hud::context_usage::{ContextPart, ContextSource, ContextUsage};
use crate::app::HoverTarget;
use crate::components::popup_block;
use crate::{App, Theme};
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Clear, Padding, Paragraph},
    Frame,
};

/// Columns of the card, borders included, on a Chat column that wide.
const WIDTH: u16 = 42;
/// Fewest columns the card is drawn in.
const MIN_WIDTH: u16 = 24;
/// Rows of the card without part rows: its borders, the share and the bar.
const BASE_ROWS: u16 = 4;
/// Columns the borders and the blank column inside each take.
const FRAME_COLUMNS: u16 = 4;

/// Draw the card over the bottom of the Chat column, above the ring and
/// within the columns of `chat`, the column's body, while the pointer is
/// on the ring and no modal hides it. Returns where it was drawn.
pub(super) fn render(frame: &mut Frame, chat: Rect, app: &App, theme: &Theme) -> Option<Rect> {
    if app.host_rings() || app.hover() != Some(HoverTarget::ContextRing) || app.modal().is_some() {
        return None;
    }
    let (Some(ring), Some(usage)) = (app.context_ring_area(), app.context_usage()) else {
        return None;
    };
    let area = card_area(chat, ring, parts(&usage).count())?;
    let width = usize::from(area.width.saturating_sub(FRAME_COLUMNS));
    let rows = usize::from(area.height - BASE_ROWS);
    let mut lines = vec![summary(&usage, width, theme), bar(&usage, width, theme)];
    lines.extend(
        parts(&usage)
            .take(rows)
            .map(|(part, tokens)| part_row(part, tokens, width, theme)),
    );
    let block = popup_block(Some("CONTEXT"), Some("click for details"), theme)
        .padding(Padding::horizontal(1));
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(lines).block(block), area);
    Some(area)
}

/// Where the card goes: its bottom border on the row above `ring`, its
/// right edge on the ring's, kept within `chat`'s columns and below its
/// top, with `parts` rows under the bar and fewer when the column above
/// the ring is short. `None` without room for the share and the bar.
fn card_area(chat: Rect, ring: Rect, parts: usize) -> Option<Rect> {
    let floor = ring.y;
    let height = u16::try_from(parts)
        .unwrap_or(u16::MAX)
        .saturating_add(BASE_ROWS)
        .min(floor.saturating_sub(chat.y));
    if height < BASE_ROWS {
        return None;
    }
    let right = ring.right().min(chat.right());
    let mut width = WIDTH.min(chat.width);
    let mut x = right.saturating_sub(width);
    if x < chat.x {
        x = chat.x;
        width = width.min(chat.right().saturating_sub(x));
    }
    (width >= MIN_WIDTH).then(|| Rect {
        x,
        y: floor - height,
        width,
        height,
    })
}

/// The parts with tokens, in the panel's order, but free space.
fn parts(usage: &ContextUsage) -> impl Iterator<Item = (ContextPart, u64)> + '_ {
    usage
        .parts
        .iter()
        .copied()
        .filter(|&(part, tokens)| tokens > 0 && part != ContextPart::Free)
}

/// `25% full` and `50.0k / 200k tokens` at the right, or `50.0k tokens`
/// with no window known; an estimated count starts with `~`. The share
/// warns as the ring does.
fn summary(usage: &ContextUsage, width: usize, theme: &Theme) -> Line<'static> {
    let estimate = match usage.source {
        ContextSource::Reported => "",
        ContextSource::Estimated => "~",
    };
    let used = format!("{estimate}{}", format_tokens(usage.used));
    let Some((percent, window)) = usage.percent().zip(usage.window) else {
        let style = Style::default().fg(theme.colors.text);
        return Line::from(Span::styled(format!("{used} tokens"), style));
    };
    let share = alarm_color(Some(percent), theme).unwrap_or(theme.colors.text);
    spread(
        Span::styled(format!("{percent}% full"), Style::default().fg(share)),
        Span::styled(
            format!("{used} / {} tokens", format_tokens(window)),
            Style::default().fg(theme.colors.muted),
        ),
        width,
    )
}

/// `█ Messages        37.5k`: the part's glyph in its colour, its name,
/// and its tokens at the right.
fn part_row(part: ContextPart, tokens: u64, width: usize, theme: &Theme) -> Line<'static> {
    let (glyph, color) = cell(part, theme);
    let name = Line::from(vec![
        Span::styled(format!("{glyph} "), Style::default().fg(color)),
        Span::styled(part.label(), Style::default().fg(theme.colors.text)),
    ]);
    let tokens = Span::styled(
        format_tokens(tokens),
        Style::default().fg(theme.colors.muted),
    );
    spread(name, tokens, width)
}

/// `left` and `right` at the two ends of `width` columns, a column apart
/// at least.
fn spread(left: impl Into<Line<'static>>, right: Span<'static>, width: usize) -> Line<'static> {
    let mut line = left.into();
    let used: usize = line
        .spans
        .iter()
        .chain([&right])
        .map(|span| display_width(&span.content))
        .sum();
    line.spans
        .push(Span::raw(" ".repeat(width.saturating_sub(used).max(1))));
    line.spans.push(right);
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_stands_on_the_ring_at_its_right_and_gives_up_part_rows_first() {
        let chat = Rect::new(10, 2, 100, 20);
        let ring = Rect::new(100, 23, 5, 1);
        assert_eq!(card_area(chat, ring, 5), Some(Rect::new(63, 14, 42, 9)));
        assert_eq!(
            card_area(Rect { y: 16, ..chat }, ring, 5),
            Some(Rect::new(63, 16, 42, 7)),
            "the share, the bar and three part rows on a short chat"
        );
        assert_eq!(card_area(Rect { y: 20, ..chat }, ring, 5), None);
        assert_eq!(
            card_area(Rect { width: 30, ..chat }, ring, 5).map(|area| (area.x, area.width)),
            Some((10, 30))
        );
        assert_eq!(card_area(Rect { width: 20, ..chat }, ring, 5), None);
    }

    #[test]
    fn spread_keeps_a_column_between_its_ends() {
        let text = |width| {
            let line = spread(Span::raw("ab"), Span::raw("cd"), width);
            line.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        };
        assert_eq!(text(8), "ab    cd");
        assert_eq!(text(3), "ab cd");
    }
}
