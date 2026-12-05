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
//! An icon with words sets them as a row sets its name: the icon's
//! [`ICON_COLUMNS`], [`ICON_GAP`], then the words, so a front end that
//! draws the icon across its two cells never has it touch the label.
//!
//! ```text
//!  ⧉··Copy      Small, icon and label: icon column, gap, label
//!   ⧉··Copy     Large
//!  ✕            Small, icon only
//! ✕·            Square: the icon's two columns, no padding
//! ```
//!
//! An icon-only button, at any size, marks its cells ([`Button::mark`],
//! an underline color no theme uses, as the content and shimmer marks
//! are) with how many columns it takes and which of them holds its
//! glyph. A front end that draws pixels reads the mark
//! ([`icon_button_mark`]) and draws every such button as the same square
//! (`aura_ui::design::icon_button_side`), its hover fill's corners
//! rounded (`aura_ui::design::ICON_BUTTON_RADIUS`), its icon in the middle,
//! whatever its columns. A button with words marks its cells too, in
//! another green ([`text_button_mark`]): its width and its first glyph's
//! column. Such a front end gives its hover fill the icon square's height
//! and corners, across its cells and past each side as far as a small
//! icon button's square reaches past its cells, so a row of mixed
//! buttons lines up and lights the same. A terminal has the marks
//! cleared ([`clear_button_marks`]) and shows the cells as they are.

use super::icon_view::IconView;
use crate::design::{self, ButtonSize, IconSize, ICON_COLUMNS, ICON_GAP};
use crate::themes::Theme;
use aura_ui::icon::Icon;
use ratatui::buffer::{Buffer, Cell};
use ratatui::style::{Color, Style};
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
    /// any, such as a back arrow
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
    /// character when `hosted`. An icon with words is the icon's
    /// [`IconSize::Small`] columns, [`ICON_GAP`] blank, then the words,
    /// as a row sets its icon before its name: a front end that draws
    /// the icon across its two cells still leaves the gap.
    #[must_use]
    pub fn content_text(&self, hosted: bool) -> String {
        match &self.content {
            ButtonContent::Icon(icon) => icon.glyph(hosted).to_owned(),
            ButtonContent::Label(label) => label.clone(),
            ButtonContent::IconLabel(icon, label) => {
                let icon = IconView::new(*icon, IconSize::Small, Color::Reset).text(hosted);
                format!("{icon}{:ICON_GAP$}{label}", "")
            }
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

    /// Whether it shows a glyph alone: an icon, or a mark with no words.
    #[must_use]
    pub const fn is_icon_only(&self) -> bool {
        matches!(
            self.content,
            ButtonContent::Icon(_) | ButtonContent::Mark(_, None)
        )
    }

    /// The column of its glyph, from its first.
    fn glyph_offset(&self) -> usize {
        if self.square_icon().is_some() {
            return 0;
        }
        let drawn = UnicodeWidthStr::width(self.content_text(false).as_str());
        let room = drawn.max(self.room());
        (room - drawn) / 2 + self.size.padding()
    }

    /// The mark its cells carry as their underline color, so a front end
    /// that draws pixels finds the button: for an icon-only button its
    /// width and its glyph's column, a nibble each ([`icon_button_mark`]);
    /// for one with words the same two, a byte each, in another green
    /// ([`text_button_mark`]). `None` for a button too wide to say.
    #[must_use]
    pub fn mark(&self) -> Option<Color> {
        if !self.is_icon_only() {
            let width = u8::try_from(self.width()).ok().filter(|&w| w > 0)?;
            let offset = u8::try_from(self.glyph_offset()).ok()?;
            return Some(Color::Rgb(offset, TEXT_MARK_GREEN, width));
        }
        let nibble = |n: usize| u8::try_from(n).ok().filter(|&n| n <= NIBBLE);
        let width = nibble(self.width()).filter(|&width| width > 0)?;
        let offset = nibble(self.glyph_offset())?;
        Some(Color::Rgb(0, MARK_GREEN, width << 4 | offset))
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

    /// Its style: at rest, lit or done, with its [`Self::mark`].
    #[must_use]
    pub fn style(&self, theme: &Theme) -> Style {
        let base = if self.hovered {
            design::button_hover(theme)
        } else {
            design::button_text(theme)
        };
        let base = if self.done {
            base.patch(design::button_done(theme))
        } else {
            base
        };
        self.marked(base)
    }

    /// `style` with the button's [`Self::mark`], for a caller that colors
    /// the button itself, such as on a selected row.
    #[must_use]
    pub fn marked(&self, style: Style) -> Style {
        match self.mark() {
            Some(mark) => style.underline_color(mark),
            None => style,
        }
    }

    /// The button as one span, on the row's `fill` unless it is lit.
    #[must_use]
    pub fn span(&self, theme: &Theme, hosted: bool, fill: Style) -> Span<'static> {
        Span::styled(self.text(hosted), fill.patch(self.style(theme)))
    }
}

/// The green of an icon button's mark; the content and shimmer marks'
/// is 1.
const MARK_GREEN: u8 = 2;

/// The green of a text button's mark; no other mark uses it.
const TEXT_MARK_GREEN: u8 = 3;

/// The most a nibble of the mark holds.
const NIBBLE: u8 = 0x0F;

/// Where an icon-only button that covers `cell` lies, from its mark
/// ([`Button::mark`]): the columns it takes and the column of its glyph
/// among them. `None` for a cell no such button covers.
#[must_use]
pub fn icon_button_mark(cell: &Cell) -> Option<(u16, u16)> {
    match cell.underline_color {
        Color::Rgb(0, MARK_GREEN, packed) if packed >> 4 > 0 => {
            Some((u16::from(packed >> 4), u16::from(packed & NIBBLE)))
        }
        _ => None,
    }
}

/// Where a button with words that covers `cell` lies, from its mark
/// ([`Button::mark`]): the columns it takes and the column of its first
/// glyph among them. `None` for a cell no such button covers.
#[must_use]
pub fn text_button_mark(cell: &Cell) -> Option<(u16, u16)> {
    match cell.underline_color {
        Color::Rgb(offset, TEXT_MARK_GREEN, width) if width > 0 => {
            Some((u16::from(width), u16::from(offset)))
        }
        _ => None,
    }
}

/// Clear every button's mark in `buffer`, icon-only or with words, back
/// to an ordinary underline color, so a terminal shows the cells as
/// written.
pub fn clear_button_marks(buffer: &mut Buffer) {
    for cell in &mut buffer.content {
        if icon_button_mark(cell).is_some() || text_button_mark(cell).is_some() {
            cell.underline_color = Color::Reset;
        }
    }
}

#[cfg(test)]
mod tests;
