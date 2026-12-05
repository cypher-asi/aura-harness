use super::*;
use crate::components::{ButtonContent, CopyVariant, ROW_INSET};
use crate::design::ButtonSize;
use ratatui::style::Color;

fn text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

#[test]
fn a_plain_heading_is_in_capitals_from_the_name_column() {
    let theme = Theme::cyber();
    let lines = ListHeading::plain("Yesterday").lines(30, &theme);
    assert_eq!(lines.len(), 1);
    let shown = text(&lines[0]);
    assert_eq!(shown.trim_end(), format!("{:NAME_COLUMN$}YESTERDAY", ""));
    assert_eq!(lines[0].width(), 30, "filled across");
}

#[test]
fn a_plain_heading_is_cut_to_the_row() {
    let theme = Theme::cyber();
    let line = ListHeading::plain("a very long heading indeed").title(12, &theme);
    let shown = text(&line);
    assert!(shown.trim_end().ends_with('…'), "{shown:?}");
    assert!(UnicodeWidthStr::width(shown.as_str()) <= 12);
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
        ..HeadingEdit::default()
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
        ..HeadingEdit::default()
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
        ..HeadingEdit::default()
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
    use super::super::line_view::floor_boundary;
    assert_eq!(floor_boundary("é", 1), 0);
    assert_eq!(floor_boundary("ab", 9), 2);
}

#[test]
fn a_heading_with_a_count_ends_in_it_one_column_in_from_the_border() {
    let theme = Theme::cyber();
    let muted = Some(theme.colors.muted);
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
        assert_eq!(count.map(|span| span.style.fg), Some(muted), "{line:?}");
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

/// The column `needle` starts at in `line`, counted in cells.
fn column_of(line: &Line<'_>, needle: &str) -> usize {
    let shown = text(line);
    let at = shown.find(needle).expect("drawn");
    UnicodeWidthStr::width(&shown[..at])
}

#[test]
fn headings_line_up_with_item_rows() {
    let theme = Theme::cyber();
    let cell = crate::components::cell_style(&theme, CellState::Normal, design::item_text(&theme));
    let item =
        crate::components::list_row(30, 0, StatusIcon::new("●", Color::Gray), "name", cell, None);
    let (icon, name) = (column_of(&item, "●"), column_of(&item, "name"));
    let foldable = ListHeading::foldable("label", true).title(30, &theme);
    assert_eq!(
        column_of(&foldable, "▾"),
        icon,
        "the chevron sits in the icon column"
    );
    assert_eq!(column_of(&foldable, "LABEL"), name);
    let plain = ListHeading::plain("label").title(30, &theme);
    assert_eq!(
        column_of(&plain, "LABEL"),
        name,
        "plain and foldable line up"
    );
    assert_eq!(name, NAME_COLUMN);
}

#[test]
fn a_headings_label_is_the_secondary_gray_on_the_content_face() {
    let theme = Theme::cyber();
    for heading in [
        ListHeading::plain("label"),
        ListHeading::foldable("label", false),
    ] {
        for hovered in [false, true] {
            let line = heading.clone().with_hover(hovered).title(30, &theme);
            let label = line
                .spans
                .iter()
                .find(|span| span.content.contains("LABEL"));
            let style = label.expect("drawn").style;
            assert_eq!(style.fg, Some(theme.colors.list_secondary), "{line:?}");
            assert_eq!(style.underline_color, Some(crate::components::CONTENT_MARK));
        }
    }
}

#[test]
fn a_button_ends_the_heading_after_its_count() {
    let theme = Theme::cyber();
    let button = CopyButton::new(CopyVariant::IconOnly, ButtonSize::Small);
    let heading = ListHeading::foldable("channel", true)
        .with_count(3)
        .with_button(button);
    let line = heading.title(24, &theme);
    let shown = text(&line);
    assert!(shown.ends_with(" 3  ⧉  "), "{shown:?}");
    assert_eq!(line.width(), 24);
    let columns = heading.button_columns(24).expect("room for it");
    assert_eq!(columns, 24 - ROW_INSET - button.width()..24 - ROW_INSET);
    assert_eq!(column_of(&line, "⧉"), columns.start + 1);
}

#[test]
fn a_long_label_is_cut_so_the_count_and_the_button_stay() {
    let theme = Theme::cyber();
    let button = CopyButton::new(CopyVariant::Labeled, ButtonSize::Small);
    let heading = ListHeading::plain("a very long heading indeed")
        .with_count(7)
        .with_button(button);
    let line = heading.title(26, &theme);
    let shown = text(&line);
    assert!(shown.contains('…'), "{shown:?}");
    assert!(shown.contains(" 7 "), "{shown:?}");
    assert!(shown.contains("⧉  Copy"), "{shown:?}");
    assert_eq!(line.width(), 26);
}

#[test]
fn a_copied_button_keeps_its_columns() {
    let theme = Theme::cyber();
    let button = CopyButton::new(CopyVariant::Labeled, ButtonSize::Small);
    let rest = ListHeading::foldable("project", true).with_button(button);
    let copied = ListHeading::foldable("project", true).with_button(button.with_copied(true));
    assert_eq!(rest.button_columns(30), copied.button_columns(30));
    assert!(text(&copied.title(30, &theme)).contains("✓  Copied"));
    assert_eq!(copied.title(30, &theme).width(), 30);
}

#[test]
fn a_row_too_narrow_for_the_button_leaves_it_out() {
    let theme = Theme::cyber();
    let button = CopyButton::new(CopyVariant::Labeled, ButtonSize::Large);
    let heading = ListHeading::foldable("x", true).with_button(button);
    assert_eq!(heading.button_columns(12), None);
    assert!(!text(&heading.title(12, &theme)).contains("Copy"));
}

#[test]
fn an_item_rows_fold_chevron_is_the_headings_in_the_icon_gray() {
    let theme = Theme::cyber();
    for (open, icon) in [(true, Icon::FoldOpen), (false, Icon::FoldClosed)] {
        for icons in [false, true] {
            let lead = icon_lead(fold_chevron(open, icons, &theme), Style::default());
            let glyph = &lead[1];
            assert_eq!(glyph.content.as_ref(), icon.glyph(icons));
            assert_eq!(glyph.style.fg, Some(design::icon_color(&theme)));
            let heading = ListHeading::foldable("x", open).with_icons(icons);
            let title = text(&heading.title(20, &theme));
            assert!(
                title.starts_with(&format!(" {}", icon.glyph(icons))),
                "{title:?}"
            );
            let columns: usize = lead.iter().map(Span::width).sum();
            assert_eq!(
                columns, NAME_COLUMN,
                "the name starts where a heading's label does"
            );
        }
    }
}

#[test]
fn the_fold_chevron_says_whether_its_row_is_open() {
    let theme = Theme::cyber();
    for open in [true, false] {
        for icons in [false, true] {
            let chevron = fold_chevron(open, icons, &theme);
            assert_eq!(fold_state(&chevron), Some(open), "{open} {icons}");
        }
    }
    let dot = StatusIcon::new("●", Color::Reset);
    assert_eq!(fold_state(&dot), None, "any other icon folds nothing");
}

fn drawer_heading() -> ListHeading {
    let toggle = Button::new(ButtonContent::Icon(Icon::Subtract), ButtonSize::Small);
    let more = Button::new(ButtonContent::Label("+4 more".into()), ButtonSize::Small);
    ListHeading::foldable("To-do", true)
        .with_detail(vec![Span::raw("2 active"), Span::raw(" · 5 done")])
        .with_actions(vec![more, toggle])
}

#[test]
fn a_drawer_heading_reads_label_detail_then_its_actions_at_the_right() {
    let theme = Theme::cyber();
    let heading = drawer_heading();
    let shown = text(&heading.title(50, &theme));
    assert_eq!(UnicodeWidthStr::width(shown.as_str()), 50, "filled across");
    let label = shown.find("TO-DO").expect("label");
    assert_eq!(UnicodeWidthStr::width(&shown[..label]), NAME_COLUMN);
    assert!(shown.contains("TO-DO  2 active · 5 done"), "{shown:?}");
    assert!(shown.ends_with(" +4 more   —  "), "{shown:?}");
}

#[test]
fn action_columns_are_where_each_action_is_drawn() {
    let theme = Theme::cyber();
    let heading = drawer_heading();
    let columns = heading.action_columns(50);
    assert_eq!(columns, vec![36..45, 46..49], "BUTTON_GAP apart");
    let cells: Vec<String> = {
        let shown = text(&heading.title(50, &theme));
        let chars: Vec<char> = shown.chars().collect();
        columns
            .iter()
            .map(|range| chars[range.clone()].iter().collect())
            .collect()
    };
    assert_eq!(cells, vec![" +4 more ".to_owned(), " — ".to_owned()]);
    assert_eq!(columns.last().map(|r| r.end), Some(50 - ROW_INSET));
}

#[test]
fn actions_keep_the_gap_before_a_copy_button() {
    let theme = Theme::cyber();
    let copy = CopyButton::new(CopyVariant::IconOnly, ButtonSize::Small);
    let heading = drawer_heading().with_button(copy);
    let button = heading.button_columns(50).expect("the copy button fits");
    let actions = heading.action_columns(50);
    assert_eq!(
        actions.last().map(|r| r.end + BUTTON_GAP),
        Some(button.start)
    );
    assert_eq!(heading.actions_width(), 9 + BUTTON_GAP + 3);
    let shown = text(&heading.title(50, &theme));
    assert_eq!(UnicodeWidthStr::width(shown.as_str()), 50);
    assert!(shown.ends_with(" +4 more   —   ⧉  "), "{shown:?}");
}

#[test]
fn a_narrow_heading_cuts_its_detail_before_its_label_and_drops_actions_that_do_not_fit() {
    let theme = Theme::cyber();
    let heading = drawer_heading();
    let shown = text(&heading.title(28, &theme));
    assert!(shown.contains("TO-DO"), "{shown:?}");
    assert!(shown.contains('…'), "detail cut: {shown:?}");
    assert!(heading.action_columns(12).is_empty());
    assert!(!text(&heading.title(12, &theme)).contains('—'));
}

#[test]
fn a_heading_without_detail_or_actions_draws_as_before() {
    let theme = Theme::cyber();
    let plain = ListHeading::foldable("active", true).with_count(3);
    let with_none = plain
        .clone()
        .with_detail(Vec::new())
        .with_actions(Vec::new());
    assert_eq!(plain.title(30, &theme), with_none.title(30, &theme));
}

#[test]
fn an_edited_headings_selection_is_drawn_in_the_text_selection_colors() {
    let theme = Theme::cyber();
    let (fill, ink) = theme.colors.text_selection();
    let mut heading = ListHeading::foldable("old", true);
    heading.edit = Some(HeadingEdit {
        text: "Personal".into(),
        caret: 8,
        selection: Some(0..8),
        start: 0,
    });
    let line = heading.title(30, &theme);
    let lit: String = line
        .spans
        .iter()
        .filter(|span| span.style.bg == Some(fill) && span.style.fg == Some(ink))
        .map(|span| span.content.as_ref())
        .collect();
    assert_eq!(lit, "Personal");
    assert_eq!(line.width(), 30);
}
