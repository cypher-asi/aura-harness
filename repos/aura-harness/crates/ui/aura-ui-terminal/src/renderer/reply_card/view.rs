//! The reply card's lines and its zui tree: the card's box, its fill
//! covering what was under it, and its four lines placed on its rows.

use super::style;
use crate::components::{truncate_line, Button};
use crate::design::card_border;
use crate::renderer::text::display_width;
use crate::zui_look::{lines, TermColors};
use crate::Theme;
use aura_ui::popup::PopupEdge;
use aura_ui::reply::ReplyTo;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use zui::Node;

/// What starts the card's first line.
const MARK: &str = "↩ ";

/// What the card says before the author.
const LEAD: &str = "Replying to ";

/// How the card is drawn.
pub(super) struct Look<'a> {
    pub(super) theme: &'a Theme,
    /// The close button, lit or not
    pub(super) close: &'a Button,
    /// The front end draws the edges and icons itself
    pub(super) hosted: bool,
    /// The front end draws icons, or the terminal's font has them
    pub(super) icons: bool,
}

/// The card's lines, `width` columns wide: its top edge, `↩ Replying to
/// <author>` with the close button at its end, the quote's first words,
/// and its bottom edge.
pub(super) fn card_lines(reply: &ReplyTo, width: u16, look: &Look<'_>) -> Vec<Line<'static>> {
    let edge = Style::default().fg(card_border(look.theme));
    let glyph = |edge: PopupEdge| edge.glyph(look.hosted);
    let across = usize::from(width.saturating_sub(2));
    let rule = |left: PopupEdge, line: PopupEdge, right: PopupEdge| {
        Line::from(Span::styled(
            format!(
                "{}{}{}",
                glyph(left),
                glyph(line).repeat(across),
                glyph(right)
            ),
            edge,
        ))
    };
    let side = |inside: Vec<Span<'static>>| {
        let mut spans = vec![Span::styled(glyph(PopupEdge::Left), edge), Span::raw(" ")];
        spans.extend(inside);
        spans.push(Span::styled(glyph(PopupEdge::Right), edge));
        Line::from(spans)
    };
    // Inside the edges: a blank column, the words, and the close button
    // up to the right edge.
    let room = across.saturating_sub(1);
    vec![
        rule(PopupEdge::TopLeft, PopupEdge::Top, PopupEdge::TopRight),
        side(head_spans(reply, room, look)),
        side(excerpt_spans(reply, room, look.theme)),
        rule(
            PopupEdge::BottomLeft,
            PopupEdge::Bottom,
            PopupEdge::BottomRight,
        ),
    ]
}

/// `↩ Replying to <author>`, cut to fit, then the close button at the end
/// of `room` columns.
fn head_spans(reply: &ReplyTo, room: usize, look: &Look<'_>) -> Vec<Span<'static>> {
    let colors = &look.theme.colors;
    let muted = Style::default().fg(colors.muted);
    let button = look.close.span(look.theme, look.icons, Style::default());
    let words_room = room.saturating_sub(look.close.width() + 1);
    let lead = format!("{MARK}{LEAD}");
    let author_room = words_room.saturating_sub(display_width(&lead));
    let author = truncate_line(&reply.author, author_room);
    let used = display_width(&lead) + display_width(&author);
    let gap = room.saturating_sub(used + look.close.width());
    vec![
        Span::styled(lead, muted),
        Span::styled(
            author,
            Style::default()
                .fg(colors.text)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" ".repeat(gap)),
        button,
    ]
}

/// The quote's first words in `muted`, cut to `room` columns less the
/// blank column before the right edge, padded to all of them.
fn excerpt_spans(reply: &ReplyTo, room: usize, theme: &Theme) -> Vec<Span<'static>> {
    let words = truncate_line(reply.excerpt(), room.saturating_sub(1));
    let pad = room.saturating_sub(display_width(&words));
    vec![
        Span::styled(words, Style::default().fg(theme.colors.muted)),
        Span::raw(" ".repeat(pad)),
    ]
}

/// The card as a zui tree: its box, in the card's fill, with `shown` on
/// its rows, one a row from the top.
pub(super) fn node(shown: &[Line<'_>], width: u16, colors: &mut TermColors) -> Node {
    let rows = (0..u16::MAX).zip(shown).map(|(row, line)| {
        let at = zui::Rect::new(0.0, f32::from(row), f32::from(width), 1.0);
        Node::rich(lines::runs(line, colors)).place(at)
    });
    Node::stack()
        .class(style::CARD)
        .children(rows.collect::<Vec<_>>())
}
