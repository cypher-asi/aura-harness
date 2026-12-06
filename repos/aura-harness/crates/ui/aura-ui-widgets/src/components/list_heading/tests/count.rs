//! A heading's count at its right end: where it sits, how it is cut,
//! and its look, secondary terminal text.

use super::text;
use crate::components::{HeadingEdit, ListHeading};
use crate::design;
use crate::themes::Theme;
use ratatui::style::Style;

#[test]
fn a_heading_with_a_count_ends_in_it_one_column_in_from_the_border() {
    let theme = Theme::cyber();
    for (heading, starts) in [
        (ListHeading::foldable("agents", true), " ▾  AGENTS"),
        (ListHeading::plain("agents"), "    AGENTS"),
    ] {
        let line = heading.with_count(12).title(20, &theme);
        let shown = text(&line);
        assert!(shown.starts_with(starts), "{shown:?}");
        assert!(shown.ends_with(" 12 "), "{shown:?}");
        assert_eq!(line.width(), 20, "filled across: {shown:?}");
        let count = line.spans.iter().find(|span| span.content.trim() == "12");
        assert_eq!(
            count.map(|span| span.style.fg),
            Some(Some(theme.colors.secondary)),
            "{line:?}"
        );
    }
}

/// The shared heading draws its right side, the count, as secondary
/// terminal text, so every header that shows a count reads the same;
/// its label on the left stays in the heading's look.
#[test]
fn a_heading_s_right_side_count_is_secondary_terminal_text() {
    let theme = Theme::cyber();
    for hovered in [false, true] {
        let line = ListHeading::foldable("active", true)
            .with_count(3)
            .with_hover(hovered)
            .title(24, &theme);
        let count = line
            .spans
            .iter()
            .find(|span| span.content.trim() == "3")
            .map(|span| span.style);
        let expected_fill = hovered.then_some(theme.colors.surface_hover);
        assert_eq!(
            count,
            Some(design::header_fact(
                &theme,
                expected_fill.map_or_else(Style::default, |bg| Style::default().bg(bg))
            )),
            "hovered {hovered}: {line:?}"
        );
        assert!(count.is_some_and(design::is_terminal_text), "{line:?}");
        let label = line.spans.iter().find(|span| span.content == "ACTIVE");
        assert!(
            label.is_some_and(|span| !design::is_terminal_text(span.style)),
            "the label keeps the heading's look: {line:?}"
        );
    }
}

#[test]
fn the_foldable_heading_with_a_count_reads_as_the_left_panels_sections_did() {
    let theme = Theme::cyber();
    let line = ListHeading::foldable("AGENTS", true).with_count(12);
    assert_eq!(text(&line.title(20, &theme)), " ▾  AGENTS       12 ");
}

#[test]
fn a_long_label_is_cut_so_the_count_stays() {
    let theme = Theme::cyber();
    for heading in [
        ListHeading::foldable("a very long heading indeed", false),
        ListHeading::plain("a very long heading indeed"),
    ] {
        let line = heading.with_count(345).title(20, &theme);
        let shown = text(&line);
        assert!(shown.contains('…'), "the label is cut: {shown:?}");
        assert!(shown.ends_with(" 345 "), "{shown:?}");
        assert_eq!(line.width(), 20, "{shown:?}");
    }
}

#[test]
fn a_hovered_heading_fills_under_its_count_too() {
    let theme = Theme::cyber();
    let hover = Some(theme.colors.surface_hover);
    for heading in [
        ListHeading::plain("today"),
        ListHeading::foldable("x", true),
    ] {
        let line = heading.with_count(3).with_hover(true).title(24, &theme);
        assert_eq!(line.width(), 24);
        assert!(text(&line).ends_with(" 3 "), "{line:?}");
        assert!(
            line.spans.iter().all(|span| span.style.bg == hover),
            "{line:?}"
        );
    }
}

#[test]
fn an_edited_heading_shows_no_count() {
    let theme = Theme::cyber();
    let mut heading = ListHeading::foldable("old", true).with_count(7);
    heading.edit = Some(HeadingEdit {
        text: "Personal".into(),
        caret: 8,
        ..HeadingEdit::default()
    });
    let shown = text(&heading.title(30, &theme));
    assert!(!shown.contains('7'), "{shown:?}");
}

#[test]
fn a_heading_without_a_count_ends_in_blanks() {
    let theme = Theme::cyber();
    let plain = ListHeading::plain("today").title(20, &theme);
    assert_eq!(text(&plain).trim_end(), "    TODAY");
    let folded = text(&ListHeading::foldable("x", false).title(12, &theme));
    assert_eq!(folded.trim_end(), " ▸  X");
}
