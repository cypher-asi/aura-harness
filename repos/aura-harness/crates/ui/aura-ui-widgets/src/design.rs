//! The design system for the terminal UI and the desktop that paints it:
//! the shared tokens ([`aura_ui::design`]) and the color roles over the
//! theme. Components take their sizes, spacing, motion and colors from
//! here instead of naming them; `docs/design-system.md` describes them.

pub use aura_ui::design::*;

use crate::components::{as_content, TERMINAL_MARK};
use crate::themes::Theme;
use ratatui::style::{Color, Modifier, Style};

/// A heading's label: item size on the content face, in the secondary
/// gray. It is drawn in capitals.
#[must_use]
pub fn heading_text(theme: &Theme) -> Style {
    as_content(theme, Style::default().fg(theme.colors.list_secondary))
}

/// An item's name or title, the list's first tier.
#[must_use]
pub fn item_text(theme: &Theme) -> Style {
    as_content(theme, Style::default().fg(theme.colors.list_primary))
}

/// An icon at rest: a row's chevron, a button's icon.
#[must_use]
pub const fn icon_color(theme: &Theme) -> Color {
    theme.colors.muted
}

/// A button at rest: its content in the muted gray, on no fill.
#[must_use]
pub fn button_text(theme: &Theme) -> Style {
    Style::default().fg(theme.colors.muted)
}

/// A button under the pointer: the item gray on the hover fill.
#[must_use]
pub fn button_hover(theme: &Theme) -> Style {
    Style::default()
        .fg(theme.colors.list_primary)
        .bg(theme.colors.surface_hover)
}

/// A button showing it worked, such as a copy button's check: the
/// accent.
#[must_use]
pub fn button_done(theme: &Theme) -> Style {
    Style::default().fg(theme.colors.success)
}

/// An attachment token in the input, `[image N]` or `[file N]` with its
/// attachment waiting under it: the accent, so it reads as one object
/// rather than typed text.
#[must_use]
pub fn attachment_token(theme: &Theme) -> Style {
    Style::default().fg(theme.colors.success)
}

/// A card's fill, such as the chat's plan card: a shade lighter than the
/// chat behind it.
#[must_use]
pub const fn card_fill(theme: &Theme) -> Color {
    theme.colors.surface
}

/// A card's fill under the pointer: the hover fill buttons take.
#[must_use]
pub const fn card_hover(theme: &Theme) -> Color {
    theme.colors.surface_hover
}

/// A card's rounded border.
#[must_use]
pub const fn card_border(theme: &Theme) -> Color {
    theme.colors.faint
}

/// Identifiers and inline code in prose (an agent code, a path, a commit
/// hash, a queue id): the terminal face in the secondary gray, as the
/// chat's system lines read, over `rest`'s other attributes. The face is
/// carried by [`TERMINAL_MARK`], which [`is_terminal_text`] reads.
#[must_use]
pub fn terminal_text(theme: &Theme, rest: Style) -> Style {
    rest.fg(theme.colors.secondary)
        .underline_color(TERMINAL_MARK)
}

/// Inline code in prose (`` `gh auth login` ``): [`terminal_text`] on the
/// code box's gray, `surface`, so it reads as code against the line. The
/// identifiers around it keep no shade. This brings back the shade the
/// Dec 4 change took away, at the user's request.
#[must_use]
pub fn inline_code(theme: &Theme, rest: Style) -> Style {
    terminal_text(theme, rest).bg(theme.colors.surface)
}

/// A header's count or fact at its far right (`3`, `128 LINES`,
/// `AGENT/ASK`): secondary terminal text ([`terminal_text`]) over
/// `rest`, so its fill stays. Every header that ends in one takes it
/// from here, while its title on the left keeps the heading's look.
#[must_use]
pub fn header_fact(theme: &Theme, rest: Style) -> Style {
    terminal_text(theme, rest)
}

/// The color of [`header_fact`], for a header that hands its fact to a
/// front end as a color alone, such as a panel bar's info cell.
#[must_use]
pub const fn header_fact_color(theme: &Theme) -> Color {
    theme.colors.secondary
}

/// Whether `style` is [`terminal_text`]: set in the terminal face inside
/// prose.
#[must_use]
pub fn is_terminal_text(style: Style) -> bool {
    style.underline_color == Some(TERMINAL_MARK)
}

/// A link: `rest` until the pointer is on it, then underlined, as the
/// chat's links are.
#[must_use]
pub fn link_style(rest: Style, hovered: bool) -> Style {
    if hovered {
        rest.add_modifier(Modifier::UNDERLINED)
    } else {
        rest
    }
}

/// A link to an agent: `rest` at rest, and in the accent and underlined
/// under the pointer, as the chat's agent codes light. Every agent link
/// drawn on the grid takes its look from here.
#[must_use]
pub fn agent_link_style(theme: &Theme, rest: Style, hovered: bool) -> Style {
    if hovered {
        link_style(rest.fg(theme.colors.success), true)
    } else {
        rest
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::CONTENT_MARK;

    #[test]
    fn headings_are_the_secondary_gray_on_the_content_face() {
        let theme = Theme::default();
        let style = heading_text(&theme);
        assert_eq!(style.fg, Some(theme.colors.list_secondary));
        assert_eq!(style.underline_color, Some(CONTENT_MARK));
        assert_eq!(item_text(&theme).fg, Some(theme.colors.list_primary));
    }

    #[test]
    fn a_hovered_button_takes_the_hover_fill() {
        let theme = Theme::default();
        assert_eq!(button_hover(&theme).bg, Some(theme.colors.surface_hover));
        assert_eq!(button_text(&theme).bg, None);
    }

    #[test]
    fn an_attachment_token_is_the_accent() {
        let theme = Theme::default();
        assert_eq!(attachment_token(&theme).fg, Some(theme.colors.success));
        assert_eq!(attachment_token(&theme).bg, None);
    }

    #[test]
    fn a_card_is_the_surface_lit_to_the_hover_fill_in_a_faint_border() {
        let theme = Theme::default();
        assert_eq!(card_fill(&theme), theme.colors.surface);
        assert_eq!(card_hover(&theme), theme.colors.surface_hover);
        assert_eq!(card_border(&theme), theme.colors.faint);
    }

    #[test]
    fn terminal_text_is_the_secondary_gray_marked_for_the_terminal_face() {
        let theme = Theme::default();
        let rest = Style::default()
            .fg(theme.colors.text)
            .add_modifier(Modifier::ITALIC);
        let style = terminal_text(&theme, rest);
        assert_eq!(style.fg, Some(theme.colors.secondary));
        assert_eq!(style.bg, None, "identifiers have no shade");
        assert!(
            style.add_modifier.contains(Modifier::ITALIC),
            "keeps the rest"
        );
        assert!(is_terminal_text(style));
        assert!(!is_terminal_text(rest));
        assert!(!is_terminal_text(
            Style::default().fg(theme.colors.secondary)
        ));
    }

    #[test]
    fn inline_code_is_terminal_text_on_the_code_boxs_gray() {
        let theme = Theme::default();
        let rest = Style::default().add_modifier(Modifier::ITALIC);
        let style = inline_code(&theme, rest);
        assert!(is_terminal_text(style));
        assert_eq!(style.fg, Some(theme.colors.secondary));
        assert_eq!(style.bg, Some(theme.colors.surface));
        assert!(style.add_modifier.contains(Modifier::ITALIC));
    }

    #[test]
    fn a_header_fact_is_secondary_terminal_text_on_the_header_fill() {
        let theme = Theme::default();
        let fill = Style::default().bg(theme.colors.surface_hover);
        let style = header_fact(&theme, fill);
        assert!(is_terminal_text(style));
        assert_eq!(style.fg, Some(theme.colors.secondary));
        assert_eq!(style.fg, Some(header_fact_color(&theme)));
        assert_eq!(style.bg, Some(theme.colors.surface_hover), "keeps the fill");
    }

    #[test]
    fn a_link_is_underlined_only_under_the_pointer() {
        let rest = Style::default().fg(Color::Gray);
        assert_eq!(link_style(rest, false), rest);
        let lit = link_style(rest, true);
        assert!(lit.add_modifier.contains(Modifier::UNDERLINED));
        assert_eq!(lit.fg, Some(Color::Gray), "its own color");
    }

    #[test]
    fn an_agent_link_takes_the_accent_and_underline_under_the_pointer() {
        let theme = Theme::default();
        let rest = Style::default().fg(theme.colors.muted);
        assert_eq!(agent_link_style(&theme, rest, false), rest);
        let lit = agent_link_style(&theme, rest, true);
        assert_eq!(lit.fg, Some(theme.colors.success));
        assert!(lit.add_modifier.contains(Modifier::UNDERLINED));
    }
}
