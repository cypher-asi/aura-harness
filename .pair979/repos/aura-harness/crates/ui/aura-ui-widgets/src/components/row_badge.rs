//! The markers a list row draws right after its name, and the cloud in
//! its cloud column.

use super::CONTENT_MARK;
use ratatui::{
    style::{Color, Style},
    text::Span,
};
use unicode_width::UnicodeWidthStr;

/// What an agent row says after its name when the agent is in plan mode.
pub const PLAN_BADGE: &str = " (P)";

/// The fewest name columns a row keeps beside its badge; narrower rows
/// drop the badge instead.
pub(super) const MIN_NAME_BESIDE_BADGE: usize = 2;

/// A short marker drawn right after a row's name in its own color, which
/// it keeps on selected and hovered rows. The name is cut to make room for
/// it, so it stays visible after a long name. Words are set in the name's
/// face, so where the content face is proportional they still follow the
/// name; a shape, such as a fold chevron, keeps to its cells.
#[derive(Debug, Clone, Copy)]
pub struct RowBadge<'a> {
    pub text: &'a str,
    pub color: Color,
    /// A second marker right after it, in its own color: the owner of
    /// another user's cloud agent after its plan-mode `(P)`, so neither
    /// hides the other
    pub then: Option<(&'a str, Color)>,
    /// Whether it is words rather than a shape
    pub words: bool,
}

/// A cloud agent's cloud, drawn after a blank in its row's cloud column
/// ([`super::AgentRowEnd::with_cloud`]), so the clouds of a list line up
/// beside its times, or sit just left of a code, which is right-aligned:
/// `text` (`☁ `, or `☁ !` while its node couldn't be updated) in `color`,
/// which it keeps on selected and hovered rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowCloud<'a> {
    pub text: &'a str,
    pub color: Color,
}

impl<'a> RowBadge<'a> {
    /// The words `text` in `color`, with no second marker.
    #[must_use]
    pub const fn new(text: &'a str, color: Color) -> Self {
        Self {
            text,
            color,
            then: None,
            words: true,
        }
    }

    /// The shape `text` in `color`, with no second marker.
    #[must_use]
    pub const fn shape(text: &'a str, color: Color) -> Self {
        Self {
            words: false,
            ..Self::new(text, color)
        }
    }

    /// Columns the badge takes, both markers counted.
    pub(super) fn width(&self) -> usize {
        let then = self.then.map_or(0, |(text, _)| text.width());
        self.text.width() + then
    }

    /// The badge on a row's `fill`, after a name in the content face when
    /// `content` is.
    pub(super) fn spans<'s>(&self, fill: Style, content: bool) -> Vec<Span<'s>> {
        let style = |color: Color| {
            let style = fill.fg(color);
            if content && self.words {
                style.underline_color(CONTENT_MARK)
            } else {
                style
            }
        };
        std::iter::once((self.text, self.color))
            .chain(self.then)
            .map(|(text, color)| Span::styled(text.to_string(), style(color)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_take_the_names_face_and_a_shape_keeps_to_its_cells() {
        let fill = Style::default().bg(Color::Black);
        let words = RowBadge {
            then: Some((" Alice", Color::Gray)),
            ..RowBadge::new(PLAN_BADGE, Color::Green)
        };
        let marks = |badge: RowBadge<'_>, content: bool| -> Vec<_> {
            let spans = badge.spans(fill, content);
            spans
                .iter()
                .map(|span| span.style.underline_color)
                .collect()
        };
        assert_eq!(marks(words, true), [Some(CONTENT_MARK); 2]);
        assert_eq!(marks(words, false), [None; 2], "after a name on the grid");
        let fold = RowBadge::shape(" ▸", Color::Gray);
        assert_eq!(marks(fold, true), [None]);

        let spans = words.spans(fill, true);
        let text: String = spans.iter().map(|span| span.content.as_ref()).collect();
        assert_eq!(text, " (P) Alice");
        assert_eq!(spans[0].style.fg, Some(Color::Green), "in its own color");
        assert_eq!(spans[1].style.bg, Some(Color::Black), "on the row's fill");
    }
}
