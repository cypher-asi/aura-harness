use super::*;
use crate::components::ROW_INSET;
use ratatui::style::Color;

fn text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

#[test]
fn a_plain_heading_is_in_capitals_from_the_icon_column() {
    let theme = Theme::cyber();
    let lines = ListHeading::plain("Yesterday").lines(30, &theme);
    assert_eq!(lines.len(), 1);
    assert_eq!(text(&lines[0]), format!("{:ROW_INSET$}YESTERDAY", ""));
}

#[test]
fn a_plain_heading_is_cut_to_the_row() {
    let theme = Theme::cyber();
    let line = ListHeading::plain("a very long heading indeed").title(12, &theme);
    let shown = text(&line);
    assert!(shown.ends_with('…'), "{shown:?}");
    assert!(UnicodeWidthStr::width(shown.as_str()) <= 12 - ROW_INSET);
}

#[test]
fn a_foldable_heading_draws_its_chevron_then_its_label_in_capitals() {
    let theme = Theme::cyber();
    let open = text(&ListHeading::foldable("companies", true).title(30, &theme));
    let folded = text(&ListHeading::foldable("companies", false).title(30, &theme));
    assert!(open.starts_with(" ▾"), "{open:?}");
    assert!(folded.starts_with(" ▸"), "{folded:?}");
    assert!(open.contains("COMPANIES"), "{open:?}");
    assert_eq!(UnicodeWidthStr::width(open.as_str()), 30, "filled across");
}

/// The heading drawn plain and with the front end's icons, as text.
fn plain_and_hosted(heading: &ListHeading) -> (String, String) {
    let theme = Theme::cyber();
    let plain = text(&heading.title(30, &theme));
    let hosted = text(&heading.clone().with_icons(true).title(30, &theme));
    (plain, hosted)
}

#[test]
fn a_hosted_chevron_takes_the_glyphs_cell_and_nothing_else_moves() {
    let mut edited = ListHeading::foldable("old", false);
    edited.edit = Some(HeadingEdit {
        text: "new".into(),
        caret: 1,
    });
    for (heading, icon) in [
        (ListHeading::foldable("companies", true), Icon::FoldOpen),
        (ListHeading::foldable("companies", false), Icon::FoldClosed),
        (edited, Icon::FoldClosed),
    ] {
        let (plain, hosted) = plain_and_hosted(&heading);
        assert_eq!(plain.replace(icon.fallback(), icon.hosted()), hosted);
        assert_eq!(
            UnicodeWidthStr::width(plain.as_str()),
            UnicodeWidthStr::width(hosted.as_str())
        );
    }
    let (plain, hosted) = plain_and_hosted(&ListHeading::plain("today"));
    assert_eq!(plain, hosted, "a plain heading has no chevron");
}

#[test]
fn the_blank_row_goes_where_the_gap_says() {
    let theme = Theme::cyber();
    let heading = ListHeading::foldable("ACTIVE", true);
    let rows = |gap| -> Vec<bool> {
        heading
            .clone()
            .with_gap(gap)
            .lines(20, &theme)
            .iter()
            .map(|line| text(line).trim().is_empty())
            .collect()
    };
    assert_eq!(rows(HeadingGap::None), [false]);
    assert_eq!(rows(HeadingGap::Above), [true, false]);
    assert_eq!(rows(HeadingGap::Below), [false, true]);
    assert_eq!(heading.clone().with_gap(HeadingGap::Above).height(), 2);
    assert_eq!(heading.height(), 1);
}

#[test]
fn a_hovered_heading_is_filled_from_border_to_border() {
    let theme = Theme::cyber();
    let hover = Some(theme.colors.surface_hover);
    for heading in [
        ListHeading::plain("today"),
        ListHeading::foldable("x", true),
    ] {
        let line = heading.with_hover(true).title(24, &theme);
        assert_eq!(line.width(), 24);
        assert!(
            line.spans.iter().all(|span| span.style.bg == hover),
            "{line:?}"
        );
    }
    let still = ListHeading::foldable("x", true).title(24, &theme);
    assert!(still.spans.iter().all(|span| span.style.bg != hover));
}

#[test]
fn an_edited_heading_shows_the_typed_text_with_the_caret_lit() {
    let theme = Theme::cyber();
    let caret_bg = Some(theme.colors.foreground);
    let mut heading = ListHeading::foldable("old", true);
    heading.edit = Some(HeadingEdit {
        text: "Personal".into(),
        caret: 3,
    });
    let line = heading.title(30, &theme);
    let shown = text(&line);
    assert!(shown.contains("Personal"), "typed as typed: {shown:?}");
    assert!(!shown.contains("OLD"), "{shown:?}");
    let lit: Vec<&str> = line
        .spans
        .iter()
        .filter(|span| span.style.bg == caret_bg)
        .map(|span| span.content.as_ref())
        .collect();
    assert_eq!(lit, ["s"]);
    assert_eq!(line.width(), 30);
}

#[test]
fn the_caret_past_the_end_is_a_lit_blank_and_stays_in_view() {
    let theme = Theme::cyber();
    let mut heading = ListHeading::plain("x");
    heading.edit = Some(HeadingEdit {
        text: "abcdefghijklmnopqrstuvwxyz".into(),
        caret: 26,
    });
    let line = heading.title(12, &theme);
    let shown = text(&line);
    assert_eq!(line.width(), 12);
    assert!(shown.contains('z'), "the end stays in view: {shown:?}");
    let caret = line
        .spans
        .iter()
        .find(|span| span.style.bg == Some(theme.colors.foreground))
        .map(|span| span.content.to_string());
    assert_eq!(caret.as_deref(), Some(" "));
    assert_ne!(Some(theme.colors.foreground), Some(Color::Reset));
}

#[test]
fn a_caret_inside_a_char_moves_back_to_its_start() {
    assert_eq!(caret_on_boundary("é", 1), 0);
    assert_eq!(caret_on_boundary("ab", 9), 2);
}
