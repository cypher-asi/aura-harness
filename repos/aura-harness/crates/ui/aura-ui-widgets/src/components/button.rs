//! A button in the design system's sizes: the one way a row, a heading,
//! a bar, a dialog or the dock draws something to click.
//!
//! It shows an icon, a label, or both, padded on each side by its size
//! ([`ButtonSize::padding`]), one row tall. A square button
//! ([`Button::square`], [`ButtonSize::Square`]) is an icon alone with no
//! padding: an [`IconView`] Small, [`ICON_COLUMNS`] by one row, square on
//! the grid. At rest it is the muted gray
//! on no fill; under the pointer the item gray on the hover fill; once
//! what it did worked ([`Button::done`]) the accent. A button may be
//! given a content width ([`Button::with_content_width`]) to centre in,
//! so one whose content changes keeps its width and nothing beside it
//! moves.
//!
//! ```text
//!  ⧉ Copy       Small, icon and label
//!   ⧉ Copy      Large
//!  ✕            Small, icon only
//! ✕·            Square: the icon's two columns, no padding
//! ```

use super::icon_view::IconView;
use crate::design::{self, ButtonSize, IconSize, ICON_COLUMNS};
use crate::themes::Theme;
use aura_ui::icon::Icon;
use ratatui::style::Style;
use ratatui::text::Span;
use unicode_width::UnicodeWidthStr;

/// What a button shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ButtonContent {
    /// An icon alone
    Icon(Icon),
    /// Words alone
    Label(String),
    /// An icon, then words
    IconLabel(Icon, String),
    /// A glyph that is not one of the icons, then words when there are
    /// any, such as the check a copy button shows once it copied
    Mark(&'static str, Option<String>),
}

/// A button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Button {
    /// What it shows
    pub content: ButtonContent,
    /// How much room it has around what it shows
    pub size: ButtonSize,
    /// Lit, as under the pointer
    pub hovered: bool,
    /// What it did worked a moment ago: drawn in the accent
    pub done: bool,
    /// Columns its content is centred in, when wider than the content
    pub content_width: usize,
}

impl Button {
    /// A button of `size` showing `content`, at rest.
    #[must_use]
    pub const fn new(content: ButtonContent, size: ButtonSize) -> Self {
        Self {
            content,
            size,
            hovered: false,
            done: false,
            content_width: 0,
        }
    }

    /// A square icon-only button showing `icon`, at rest: the small icon
    /// in its [`ICON_COLUMNS`] by one row, with no padding.
    #[must_use]
    pub const fn square(icon: Icon) -> Self {
        Self::new(ButtonContent::Icon(icon), ButtonSize::Square)
    }

    /// The same button, lit or not as under the pointer.
    #[must_use]
    pub const fn with_hover(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }

    /// The same button, drawn as having just worked or not.
    #[must_use]
    pub const fn with_done(mut self, done: bool) -> Self {
        self.done = done;
        self
    }

    /// The same button with its content centred in `columns`.
    #[must_use]
    pub const fn with_content_width(mut self, columns: usize) -> Self {
        self.content_width = columns;
        self
    }

    /// What it shows, without its padding; the icon's private-use
    /// character when `hosted`.
    #[must_use]
    pub fn content_text(&self, hosted: bool) -> String {
        match &self.content {
            ButtonContent::Icon(icon) => icon.glyph(hosted).to_owned(),
            ButtonContent::Label(label) => label.clone(),
            ButtonContent::IconLabel(icon, label) => format!("{} {label}", icon.glyph(hosted)),
            ButtonContent::Mark(mark, None) => (*mark).to_owned(),
            ButtonContent::Mark(mark, Some(label)) => format!("{mark} {label}"),
        }
    }

    /// Columns it takes: its content, at least its content width, and
    /// its padding on each side. The same whether the front end draws
    /// icons.
    #[must_use]
    pub fn width(&self) -> usize {
        if let Some(icon) = self.square_icon() {
            return icon.width();
        }
        let content = UnicodeWidthStr::width(self.content_text(false).as_str());
        content.max(self.room()) + 2 * self.size.padding()
    }

    /// What it writes, padding included, the content centred. A square
    /// icon button writes its [`IconView`]: the glyph, then the blank
    /// cell a front end that draws icons draws it across.
    #[must_use]
    pub fn text(&self, hosted: bool) -> String {
        if let Some(icon) = self.square_icon() {
            return icon.text(hosted);
        }
        let content = self.content_text(hosted);
        let drawn = UnicodeWidthStr::width(self.content_text(false).as_str());
        let room = drawn.max(self.room());
        let before = (room - drawn) / 2 + self.size.padding();
        let after = room - drawn - (room - drawn) / 2 + self.size.padding();
        format!("{}{content}{}", " ".repeat(before), " ".repeat(after))
    }

    /// The small icon a square button shows, when it shows one alone.
    /// Its color is the button's style's, so it is left unset here.
    fn square_icon(&self) -> Option<IconView> {
        match (&self.content, self.size) {
            (ButtonContent::Icon(icon), ButtonSize::Square) => Some(IconView::new(
                *icon,
                IconSize::Small,
                ratatui::style::Color::Reset,
            )),
            _ => None,
        }
    }

    /// Columns the content is centred in: its content width, and at
    /// least the icon column for a square button.
    fn room(&self) -> usize {
        match self.size {
            ButtonSize::Square => self.content_width.max(ICON_COLUMNS),
            ButtonSize::Small | ButtonSize::Large => self.content_width,
        }
    }

    /// Its style: at rest, lit or done.
    #[must_use]
    pub fn style(&self, theme: &Theme) -> Style {
        let base = if self.hovered {
            design::button_hover(theme)
        } else {
            design::button_text(theme)
        };
        if self.done {
            base.patch(design::button_done(theme))
        } else {
            base
        }
    }

    /// The button as one span, on the row's `fill` unless it is lit.
    #[must_use]
    pub fn span(&self, theme: &Theme, hosted: bool, fill: Style) -> Span<'static> {
        Span::styled(self.text(hosted), fill.patch(self.style(theme)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(size: ButtonSize) -> Button {
        Button::new(ButtonContent::IconLabel(Icon::Copy, "Copy".into()), size)
    }

    #[test]
    fn sizes_differ_only_in_padding() {
        assert_eq!(copy(ButtonSize::Small).text(false), " ⧉ Copy ");
        assert_eq!(copy(ButtonSize::Large).text(false), "  ⧉ Copy  ");
        let close = Button::new(ButtonContent::Icon(Icon::Close), ButtonSize::Small);
        assert_eq!(close.text(false), " ✕ ");
    }

    #[test]
    fn a_hosted_button_is_as_wide_as_a_drawn_one() {
        for size in [ButtonSize::Small, ButtonSize::Large] {
            let button = copy(size);
            let hosted = button.text(true);
            assert_eq!(UnicodeWidthStr::width(hosted.as_str()), button.width());
            assert!(hosted.contains(Icon::Copy.hosted()));
        }
    }

    #[test]
    fn content_is_centred_in_its_content_width() {
        let button =
            Button::new(ButtonContent::Label("ok".into()), ButtonSize::Small).with_content_width(6);
        assert_eq!(button.text(false), "   ok   ");
        assert_eq!(button.width(), 8);
    }

    #[test]
    fn a_button_lights_under_the_pointer_and_turns_the_accent_when_done() {
        let theme = Theme::default();
        let rest = copy(ButtonSize::Small);
        assert_eq!(rest.style(&theme).fg, Some(theme.colors.muted));
        assert_eq!(rest.style(&theme).bg, None);
        let lit = rest.clone().with_hover(true).style(&theme);
        assert_eq!(lit.bg, Some(theme.colors.surface_hover));
        assert_eq!(lit.fg, Some(theme.colors.list_primary));
        let done = rest.with_done(true).style(&theme);
        assert_eq!(done.fg, Some(theme.colors.success));
    }

    #[test]
    fn a_square_button_is_the_small_icons_columns_drawn_or_hosted() {
        for icon in Icon::ALL {
            let button = Button::square(icon);
            assert_eq!(button.width(), ICON_COLUMNS, "{icon:?}");
            for hosted in [false, true] {
                let text = button.text(hosted);
                assert_eq!(
                    UnicodeWidthStr::width(text.as_str()),
                    ICON_COLUMNS,
                    "{icon:?} hosted {hosted}: {text:?}"
                );
                let view = IconView::new(icon, IconSize::Small, ratatui::style::Color::Reset);
                assert_eq!(text, view.text(hosted), "{icon:?} hosted {hosted}");
            }
        }
    }

    #[test]
    fn a_hosted_square_button_has_the_blank_cell_its_icon_is_drawn_across() {
        let text = Button::square(Icon::Home).text(true);
        assert!(text.starts_with(Icon::Home.hosted()), "{text:?}");
        assert!(text.ends_with(' '), "{text:?}");
    }

    #[test]
    fn a_square_button_has_no_padding_where_small_and_large_do() {
        let square = Button::square(Icon::Close).text(false);
        assert!(square.starts_with(Icon::Close.glyph(false)), "{square:?}");
        assert_eq!(square, format!("{} ", Icon::Close.glyph(false)));
        for size in [ButtonSize::Small, ButtonSize::Large] {
            let padded = Button::new(ButtonContent::Icon(Icon::Close), size).text(false);
            assert!(padded.starts_with(' '), "{size:?}: {padded:?}");
        }
    }

    #[test]
    fn a_square_label_is_centred_in_the_icon_column() {
        let initial = Button::new(ButtonContent::Label("H".into()), ButtonSize::Square);
        assert_eq!(initial.text(false), "H ");
        assert_eq!(initial.width(), ICON_COLUMNS);
    }

    #[test]
    fn a_square_button_lights_with_the_buttons_hover_fill() {
        let theme = Theme::default();
        let rest = Button::square(Icon::Settings);
        assert_eq!(rest.style(&theme), design::button_text(&theme));
        let lit = rest.with_hover(true).style(&theme);
        assert_eq!(lit, design::button_hover(&theme));
        assert_eq!(lit.bg, Some(theme.colors.surface_hover));
    }
}
