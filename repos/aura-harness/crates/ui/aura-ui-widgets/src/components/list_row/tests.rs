use super::*;
use crate::animation::AURA_WIDTH;
use crate::themes::Theme;
use unicode_width::UnicodeWidthStr;

fn text(line: &Line<'_>) -> String {
    line.spans.iter().map(|span| &*span.content).collect()
}

#[test]
fn a_name_is_the_first_tier_and_a_meta_gray_the_second() {
    let theme = Theme::default();
    let colors = &theme.colors;
    let fg = |color| as_content(&theme, Style::default().fg(color)).fg;
    for first in [colors.text, colors.foreground, colors.primary] {
        assert_eq!(fg(first), Some(colors.list_primary), "{first:?}");
    }
    for second in [colors.muted, colors.secondary, colors.faint] {
        assert_eq!(fg(second), Some(colors.list_secondary), "{second:?}");
    }
    assert_eq!(fg(colors.error), Some(colors.error));
    assert_eq!(content_text(&theme).fg, Some(colors.list_primary));
    assert_eq!(list_secondary(&theme).fg, Some(colors.list_secondary));
    assert_eq!(chat_content(&theme).fg, Some(colors.text));
    for style in [
        content_text(&theme),
        list_secondary(&theme),
        chat_content(&theme),
    ] {
        assert_eq!(style.underline_color, Some(CONTENT_MARK));
    }
}

#[test]
fn a_long_name_wraps_under_itself_clear_of_the_time_column() {
    let theme = Theme::default();
    let title = "Wire the login handler into the session middleware";
    let names = wrap_name(30, 1, title, TIME_COLUMNS);
    assert!(names.len() > 1, "{names:?}");
    assert_eq!(names.join(" "), title, "every word, in order");
    let cell = cell_style(&theme, CellState::Normal, list_primary(&theme));
    let icon = StatusIcon::new("✓", theme.colors.success);
    let lines = wrapped_list_row(30, 1, icon, &names, cell, Some("5m"));
    assert_eq!(lines.len(), names.len());
    let column = |row: &str, name: &str| row.find(name).map(|at| row[..at].width());
    let start = column(&text(&lines[0]), &names[0]).unwrap();
    for (line, name) in lines.iter().zip(&names) {
        let row = text(line);
        assert_eq!(row.width(), 30, "{row:?}");
        assert_eq!(column(&row, name), Some(start), "{row:?}");
        assert!(name.width() <= 30 - start - TIME_COLUMNS, "{name:?}");
        let span = line.spans.iter().find(|span| span.content == *name);
        assert_eq!(
            span.and_then(|span| span.style.fg),
            Some(theme.colors.list_primary)
        );
    }
    assert!(text(&lines[0]).ends_with(" 5m "), "{:?}", text(&lines[0]));
}

#[test]
fn a_full_wrapped_line_is_not_cut_while_the_name_goes_on() {
    let theme = Theme::default();
    let width = 40;
    let columns = width - ROW_INSET - AURA_WIDTH - 1;
    let full = "x".repeat(columns);
    let title = format!("{full} {full} tail");
    let names = wrap_name(width, 0, &title, 0);
    assert_eq!(names, [full.clone(), full.clone(), "tail".to_string()]);
    let cell = cell_style(&theme, CellState::Normal, list_primary(&theme));
    let icon = StatusIcon::new("●", theme.colors.success);
    let lines = wrapped_list_row(width, 0, icon, &names, cell, None);
    let rows: Vec<String> = lines.iter().map(text).collect();
    assert!(
        rows[1].contains(&full) && !rows[1].contains('…'),
        "the line filled the row and the name goes on: {rows:?}"
    );
    assert!(rows[2].contains("tail"), "{rows:?}");
    assert!(rows.iter().all(|row| row.width() == width), "{rows:?}");
}

#[test]
fn a_name_past_the_most_rows_is_cut_on_the_last_and_one_with_no_room_is_whole() {
    let long = "word ".repeat(80);
    let names = wrap_name(24, 0, &long, 0);
    assert_eq!(names.len(), MAX_NAME_ROWS);
    assert!(names[MAX_NAME_ROWS - 1].ends_with('…'), "{names:?}");
    assert_eq!(wrap_name(0, 0, "Fix\nthe parser", 0), ["Fix the parser"]);
    assert_eq!(wrap_name(24, 0, "", 0), [""]);
}

#[test]
fn a_hosted_archive_button_takes_the_glyphs_cells_and_nothing_else_moves() {
    let theme = Theme::default();
    let cell = cell_style(&theme, CellState::Hovered, list_primary(&theme));
    let button = AgentButton::Archive.button();
    let buttons = [(AgentButton::Archive, button.style(&theme))];
    for cloud in [false, true] {
        for ago in [Some("5m"), None] {
            let end = AgentRowEnd::agent(ago).with_cloud(cloud);
            let row = |icons| {
                let icon = StatusIcon::new(" ", theme.colors.muted);
                let name = ("Agent", None);
                text(&tree_row(
                    30,
                    ("", theme.colors.faint),
                    icon,
                    name,
                    cell,
                    (&end, None),
                    (&buttons, icons),
                ))
            };
            let (plain, hosted) = (row(false), row(true));
            assert_eq!(
                plain.replace(&button.text(false), &button.text(true)),
                hosted
            );
            assert_eq!(plain.width(), hosted.width(), "{hosted:?}");
            let archive = aura_ui::icon::Icon::Archive.hosted().trim_end();
            assert!(
                hosted.contains(&format!("{archive} ")),
                "a blank after it: {hosted:?}"
            );
        }
    }
}

#[test]
fn the_archive_button_is_the_small_button_where_the_offset_says() {
    let theme = Theme::default();
    let cell = cell_style(&theme, CellState::Hovered, list_primary(&theme));
    let button = AgentButton::Archive.button();
    let lit = button.clone().with_hover(true).style(&theme);
    let buttons = [(AgentButton::Archive, lit)];
    let end = AgentRowEnd::agent(Some("5m"));
    let line = tree_row(
        30,
        ("", theme.colors.faint),
        StatusIcon::new(" ", theme.colors.muted),
        ("Agent", None),
        cell,
        (&end, None),
        (&buttons, false),
    );
    let start: usize = line
        .spans
        .iter()
        .take_while(|span| span.content != button.text(false))
        .map(ratatui::text::Span::width)
        .sum();
    let drawn = line
        .spans
        .iter()
        .find(|span| span.content == button.text(false))
        .expect("the button's span");
    assert_eq!(drawn.style.bg, Some(theme.colors.surface_hover));
    assert_eq!(drawn.style.fg, Some(theme.colors.list_primary));
    let icon = usize::from(super::super::agent_button_offset(
        30,
        &end,
        AgentButton::Archive,
    ));
    assert_eq!(start + button.size.padding(), icon, "{:?}", text(&line));
}

/// The icon glyph's span of a row whose icon is `glyph`, hosted or not.
fn icon_span(glyph: &str, icons: bool) -> Span<'static> {
    let theme = Theme::default();
    let icon = StatusIcon::new(glyph, Color::Gray).hosted(icons);
    let cell = cell_style(&theme, CellState::Normal, Style::default());
    let line = list_row(30, 0, icon, "name", cell, None);
    line.spans[1].clone()
}

#[test]
fn a_hosted_one_column_glyph_is_marked_to_be_centred() {
    for glyph in ["●", "#", "@", "⠋"] {
        let span = icon_span(glyph, true);
        assert_eq!(span.content, glyph);
        assert_eq!(span.style.underline_color, Some(ICON_MARK), "{glyph}");
        let lead = icon_lead(
            StatusIcon::new(glyph, Color::Gray).hosted(true),
            Style::default(),
        );
        assert_eq!(lead[1].style.underline_color, Some(ICON_MARK), "{glyph}");
    }
}

#[test]
fn an_icon_a_two_column_glyph_or_a_terminal_row_is_never_marked() {
    let chevron = aura_ui::icon::Icon::FoldOpen.hosted();
    for (glyph, icons) in [
        ("●", false),
        ("#", false),
        (chevron, true),
        ("◜◝", true),
        ("", true),
    ] {
        let span = icon_span(glyph, icons);
        assert_ne!(span.style.underline_color, Some(ICON_MARK), "{glyph:?}");
    }
}
