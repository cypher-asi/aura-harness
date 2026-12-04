//! An icon in the design system's sizes: the one way a row, a heading, a
//! button or a bar draws an [`Icon`].
//!
//! It writes [`Icon::glyph`]: the plain glyph in a terminal, the icon's
//! private-use character where the front end draws icons itself
//! (`hosted`), followed by blanks to the size's columns, so the desktop
//! has the blank cell after the character it draws the icon across. A
//! [`IconSize::Large`] icon has a blank on each side, a square box in a
//! bar. The icon stays on the terminal face in its own color.
//!
//! ```text
//! ⧉·      Small: two columns
//! ·⧉··    Large: four, a blank on each side
//! ```

use crate::design::IconSize;
use aura_ui::icon::Icon;
use ratatui::style::{Color, Style};
use ratatui::text::Span;
use unicode_width::UnicodeWidthStr;

/// An icon at a size, in a color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IconView {
    /// What it shows
    pub icon: Icon,
    /// How big it is drawn
    pub size: IconSize,
    /// Its color
    pub color: Color,
}

impl IconView {
    /// `icon` at `size` in `color`.
    #[must_use]
    pub const fn new(icon: Icon, size: IconSize, color: Color) -> Self {
        Self { icon, size, color }
    }

    /// The fold chevron in a row's icon column: [`Icon::FoldOpen`] (`▾`)
    /// while `open`, else [`Icon::FoldClosed`] (`▸`), at
    /// [`IconSize::Small`].
    #[must_use]
    pub const fn chevron(open: bool, color: Color) -> Self {
        let icon = if open {
            Icon::FoldOpen
        } else {
            Icon::FoldClosed
        };
        Self::new(icon, IconSize::Small, color)
    }

    /// Columns it takes, the same whether the front end draws icons.
    #[must_use]
    pub const fn width(&self) -> usize {
        self.size.columns()
    }

    /// What it writes: its glyph padded to [`Self::width`] columns, the
    /// icon's private-use character when `hosted`.
    #[must_use]
    pub fn text(&self, hosted: bool) -> String {
        let glyph = self.icon.glyph(hosted);
        let lead = match self.size {
            IconSize::Small => "",
            IconSize::Large => " ",
        };
        let used = lead.len() + UnicodeWidthStr::width(glyph);
        let trail = self.width().saturating_sub(used);
        format!("{lead}{glyph}{}", " ".repeat(trail))
    }

    /// The icon as one span on `fill`'s background, in its own color.
    #[must_use]
    pub fn span(&self, hosted: bool, fill: Style) -> Span<'static> {
        Span::styled(self.text(hosted), fill.fg(self.color))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_takes_its_sizes_columns_drawn_or_hosted() {
        for icon in Icon::ALL {
            for size in [IconSize::Small, IconSize::Large] {
                let view = IconView::new(icon, size, Color::Gray);
                for hosted in [false, true] {
                    let text = view.text(hosted);
                    assert_eq!(
                        UnicodeWidthStr::width(text.as_str()),
                        size.columns(),
                        "{icon:?} {size:?} hosted {hosted}: {text:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_hosted_icon_has_the_blank_cell_it_is_drawn_across() {
        let view = IconView::new(Icon::Copy, IconSize::Small, Color::Gray);
        let text = view.text(true);
        assert!(text.starts_with(Icon::Copy.hosted()));
        assert!(text.ends_with(' '));
        let large = IconView::new(Icon::Copy, IconSize::Large, Color::Gray).text(false);
        assert_eq!(large, " ⧉  ");
    }

    #[test]
    fn the_span_keeps_the_icons_color_on_the_fill() {
        let fill = Style::default().bg(Color::Black);
        let span = IconView::new(Icon::Close, IconSize::Small, Color::Red).span(false, fill);
        assert_eq!(span.style.fg, Some(Color::Red));
        assert_eq!(span.style.bg, Some(Color::Black));
    }

    #[test]
    fn a_chevron_fills_the_icon_column_open_or_folded() {
        let open = IconView::chevron(true, Color::Gray);
        let folded = IconView::chevron(false, Color::Gray);
        assert_eq!(open.text(false), "▾ ");
        assert_eq!(folded.text(false), "▸ ");
        assert!(open.text(true).starts_with(Icon::FoldOpen.hosted()));
        assert_eq!(open.width(), crate::design::ICON_COLUMNS);
    }
}
