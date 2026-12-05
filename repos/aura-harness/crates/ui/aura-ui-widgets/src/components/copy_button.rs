//! The standard copy button, in two variants: one labelled `Copy` and
//! one that is the copy icon alone. A click copies at once and the
//! button says so straight away with Carbon's check mark
//! ([`Icon::Checkmark`], `✓` in a terminal), `✓  Copied` or `✓`, until
//! [`crate::design::COPIED_FLASH`] has passed and it reverts. Both states
//! take the same columns, so nothing beside the button moves.
//!
//! The button only draws. Whoever draws it records where it went, and
//! the click is handled there before anything under it, so a copy
//! button on a heading copies without folding the heading
//! (`aura-ui-terminal`'s `app/copy_buttons.rs`).
//!
//! ```text
//!  ⧉··Copy     →   ✓··Copied     Labeled: icon column, ICON_GAP, label
//!  ⧉           →   ✓             IconOnly
//! ```

use super::button::{Button, ButtonContent};
use crate::design::ButtonSize;
use crate::themes::Theme;
use aura_ui::icon::Icon;
use ratatui::style::Style;
use ratatui::text::Span;
use unicode_width::UnicodeWidthStr;

/// What a copy button says on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CopyVariant {
    /// The copy icon and `Copy`; `✓  Copied` once it copied
    #[default]
    Labeled,
    /// The copy icon alone; `✓` once it copied
    IconOnly,
}

/// The check a copy button shows once it copied, as a terminal draws it:
/// [`Icon::Checkmark`]'s fallback.
pub const COPIED_MARK: &str = Icon::Checkmark.fallback();

/// The words a labelled copy button shows, at rest and once it copied.
const LABELS: (&str, &str) = ("Copy", "Copied");

/// A copy button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CopyButton {
    /// Labelled or the icon alone
    pub variant: CopyVariant,
    /// Small in a row or heading, large in a bar
    pub size: ButtonSize,
    /// It copied a moment ago
    pub copied: bool,
    /// Under the pointer
    pub hovered: bool,
}

impl CopyButton {
    /// A copy button of `variant` and `size`, at rest.
    #[must_use]
    pub const fn new(variant: CopyVariant, size: ButtonSize) -> Self {
        Self {
            variant,
            size,
            copied: false,
            hovered: false,
        }
    }

    /// The same button, showing it copied or not.
    #[must_use]
    pub const fn with_copied(mut self, copied: bool) -> Self {
        self.copied = copied;
        self
    }

    /// The same button, lit or not as under the pointer.
    #[must_use]
    pub const fn with_hover(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }

    /// The button it draws as.
    #[must_use]
    pub fn button(&self) -> Button {
        let (rest, copied) = self.contents();
        let width = |content: &ButtonContent| {
            let button = Button::new(content.clone(), self.size);
            UnicodeWidthStr::width(button.content_text(false).as_str())
        };
        let room = width(&rest).max(width(&copied));
        let content = if self.copied { copied } else { rest };
        Button::new(content, self.size)
            .with_content_width(room)
            .with_hover(self.hovered)
            .with_done(self.copied)
    }

    /// What it shows at rest, and once it copied.
    fn contents(&self) -> (ButtonContent, ButtonContent) {
        match self.variant {
            CopyVariant::Labeled => (
                ButtonContent::IconLabel(Icon::Copy, LABELS.0.to_owned()),
                ButtonContent::IconLabel(Icon::Checkmark, LABELS.1.to_owned()),
            ),
            CopyVariant::IconOnly => (
                ButtonContent::Icon(Icon::Copy),
                ButtonContent::Icon(Icon::Checkmark),
            ),
        }
    }

    /// Columns it takes, in either state.
    #[must_use]
    pub fn width(&self) -> usize {
        self.button().width()
    }

    /// What it writes; the copy icon's private-use character when
    /// `hosted`.
    #[must_use]
    pub fn text(&self, hosted: bool) -> String {
        self.button().text(hosted)
    }

    /// The button as one span on the row's `fill`.
    #[must_use]
    pub fn span(&self, theme: &Theme, hosted: bool, fill: Style) -> Span<'static> {
        self.button().span(theme, hosted, fill)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VARIANTS: [CopyVariant; 2] = [CopyVariant::Labeled, CopyVariant::IconOnly];
    const SIZES: [ButtonSize; 2] = [ButtonSize::Small, ButtonSize::Large];

    #[test]
    fn both_states_take_the_same_columns() {
        for variant in VARIANTS {
            for size in SIZES {
                let rest = CopyButton::new(variant, size);
                let copied = rest.with_copied(true);
                assert_eq!(rest.width(), copied.width(), "{variant:?} {size:?}");
                for hosted in [false, true] {
                    for button in [rest, copied] {
                        let text = button.text(hosted);
                        assert_eq!(UnicodeWidthStr::width(text.as_str()), rest.width());
                    }
                }
            }
        }
    }

    #[test]
    fn a_click_shows_copied_or_a_check() {
        let labeled = CopyButton::new(CopyVariant::Labeled, ButtonSize::Small);
        assert_eq!(labeled.text(false).trim(), "⧉  Copy");
        assert_eq!(labeled.with_copied(true).text(false).trim(), "✓  Copied");
        let icon = CopyButton::new(CopyVariant::IconOnly, ButtonSize::Small);
        assert_eq!(icon.text(false), " ⧉ ");
        assert_eq!(icon.with_copied(true).text(false), " ✓ ");
    }

    #[test]
    fn a_front_end_that_draws_icons_gets_carbons_check() {
        let check = Icon::Checkmark.hosted();
        let labeled = CopyButton::new(CopyVariant::Labeled, ButtonSize::Small).with_copied(true);
        assert_eq!(labeled.text(true).trim(), format!("{check}  Copied"));
        let icon = CopyButton::new(CopyVariant::IconOnly, ButtonSize::Small).with_copied(true);
        assert_eq!(icon.text(true).trim(), check);
    }

    #[test]
    fn the_label_keeps_the_icon_gap_at_rest_and_once_it_copied() {
        use crate::design::{ICON_COLUMNS, ICON_GAP};
        for size in SIZES {
            let rest = CopyButton::new(CopyVariant::Labeled, size);
            for (button, mark, label) in [
                (rest, "⧉", LABELS.0),
                (rest.with_copied(true), "✓", LABELS.1),
            ] {
                let text = button.text(false);
                let content = text.trim_start();
                let gap = " ".repeat(ICON_COLUMNS - 1 + ICON_GAP);
                assert!(
                    content.starts_with(&format!("{mark}{gap}{label}")),
                    "{size:?}: {text:?}"
                );
            }
        }
    }

    #[test]
    fn the_copied_state_is_drawn_in_the_accent() {
        let theme = Theme::default();
        let button = CopyButton::new(CopyVariant::IconOnly, ButtonSize::Small).with_copied(true);
        let span = button.span(&theme, false, Style::default());
        assert_eq!(span.style.fg, Some(theme.colors.success));
    }
}
