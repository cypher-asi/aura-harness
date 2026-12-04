use super::*;
use unicode_width::UnicodeWidthStr;

fn text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

#[test]
fn an_empty_field_shows_its_placeholder_at_the_name_column_muted() {
    let theme = Theme::cyber();
    let line = SearchField::new("Search channels").line(30, &theme);
    let shown = text(&line);
    assert!(shown.starts_with(" ⌕"), "{shown:?}");
    assert_eq!(
        &shown[shown.find('S').unwrap_or(0)..].trim_end(),
        &"Search channels"
    );
    let at = shown.chars().position(|c| c == 'S');
    assert_eq!(at, Some(NAME_COLUMN), "{shown:?}");
    let placeholder = line.spans.iter().find(|s| s.content.contains("Search"));
    assert_eq!(
        placeholder.and_then(|s| s.style.fg),
        Some(theme.colors.muted)
    );
    assert_eq!(UnicodeWidthStr::width(shown.as_str()), 30, "filled across");
}

#[test]
fn a_focused_field_shows_the_query_and_leaves_the_caret_to_the_front_end() {
    let theme = Theme::cyber();
    let field = SearchField::new("Search").with_query("zode", 2, true);
    let line = field.line(30, &theme);
    assert!(text(&line).contains("zode"), "{:?}", text(&line));
    assert!(
        line.spans
            .iter()
            .all(|s| s.style.bg != Some(theme.colors.foreground)),
        "no lit cell: the front end's cursor is the caret"
    );
    assert_eq!(field.caret_column(30), Some(NAME_COLUMN + 2));
    let shown: Vec<char> = text(&line).chars().collect();
    assert_eq!(shown.get(NAME_COLUMN + 2), Some(&'d'), "before the d");

    let past_end = SearchField::new("Search").with_query("zo", 2, true);
    let line = past_end.line(30, &theme);
    assert!(
        !text(&line).contains("Search"),
        "no placeholder while typing"
    );
    assert_eq!(past_end.caret_column(30), Some(NAME_COLUMN + 2));
    let empty = SearchField::new("Search").with_query("", 0, true);
    assert_eq!(
        empty.caret_column(30),
        Some(NAME_COLUMN),
        "at the name column"
    );
}

#[test]
fn the_caret_column_stays_on_the_row_as_a_long_query_scrolls() {
    let theme = Theme::cyber();
    let width = 20;
    let long = SearchField::new("Search")
        .with_query("a".repeat(40), 40, true)
        .with_add(false);
    let column = long.caret_column(width).expect("a caret");
    let plus = long.button_columns(width).expect("a +");
    assert!(column < plus.start, "{column} before the + at {plus:?}");
    let shown: Vec<char> = text(&long.line(width, &theme)).chars().collect();
    assert_eq!(shown.get(column - 1), Some(&'a'), "right after the last a");
    assert_eq!(shown.get(column), Some(&' '));
}

#[test]
fn a_selection_in_a_focused_field_keeps_its_colors() {
    let theme = Theme::cyber();
    let field = SearchField::new("Search")
        .with_query("zode", 4, true)
        .with_selection(Some(0..4));
    let line = field.line(30, &theme);
    let selected: String = line
        .spans
        .iter()
        .filter(|s| s.style.bg == Some(theme.colors.text_selection().0))
        .map(|s| s.content.as_ref())
        .collect();
    assert_eq!(selected, "zode");
}

#[test]
fn an_unfocused_query_is_drawn_without_a_caret() {
    let theme = Theme::cyber();
    let line = SearchField::new("Search")
        .with_query("acme", 4, false)
        .line(30, &theme);
    assert!(text(&line).contains("acme"));
    assert!(line
        .spans
        .iter()
        .all(|s| s.style.bg != Some(theme.colors.foreground)));
    let field = SearchField::new("Search").with_query("acme", 4, false);
    assert_eq!(field.caret_column(30), None);
}

#[test]
fn the_add_button_sits_in_the_last_columns_only_when_there_is_one() {
    let theme = Theme::cyber();
    let width = 30;
    let plain = SearchField::new("Search");
    assert_eq!(plain.button_columns(width), None);
    assert!(!text(&plain.line(width, &theme)).contains('+'));

    let field = SearchField::new("Search").with_add(false);
    let columns = field.button_columns(width).expect("room for the +");
    assert_eq!(
        columns.end, width,
        "flush with the border, as a project's +"
    );
    let shown: Vec<char> = text(&field.line(width, &theme)).chars().collect();
    let plus = shown.iter().position(|&c| c == '+');
    assert!(plus.is_some_and(|at| columns.contains(&at)), "{shown:?}");
}

#[test]
fn a_hovered_add_button_is_lit() {
    let theme = Theme::cyber();
    let line = SearchField::new("Search").with_add(true).line(30, &theme);
    let plus = line.spans.iter().find(|s| s.content.contains('+'));
    assert_eq!(
        plus.and_then(|s| s.style.bg),
        Some(theme.colors.surface_hover)
    );
}

#[test]
fn a_narrow_field_stays_one_line_and_cuts_its_text() {
    let theme = Theme::cyber();
    for width in [0, 3, 6, 9, 12] {
        let line = SearchField::new("Search integrations")
            .with_add(false)
            .line(width, &theme);
        assert!(UnicodeWidthStr::width(text(&line).as_str()) <= width.max(NAME_COLUMN + 1));
    }
    let long = SearchField::new("Search").with_query("a".repeat(40), 40, true);
    let line = long.line(20, &theme);
    assert!(UnicodeWidthStr::width(text(&line).as_str()) <= 20);
    assert!(text(&line).contains('a'), "the caret's end stays in view");
}
