use super::*;

fn text(line: &Line<'_>) -> String {
    line.spans.iter().map(|s| s.content.as_ref()).collect()
}

fn cut(shown: &str, (x, w): (u16, u16)) -> String {
    shown
        .chars()
        .skip(usize::from(x))
        .take(usize::from(w))
        .collect()
}

fn header(more: Option<(usize, bool)>, open: bool) -> Header {
    Header {
        label: "Queue",
        open,
        detail: vec![Span::raw("3 queued")],
        more,
        buttons: vec![icon_button(Icon::Maximize, false), fold_button(open, false)],
        hosted: false,
    }
}

#[test]
fn the_label_is_in_capitals_from_the_name_column_after_the_chevron() {
    let theme = Theme::cyber();
    let (line, _) = header(None, true).line(40, &theme);
    let shown = text(&line);
    assert_eq!(display_width(&shown), 40, "{shown:?}");
    let label = shown.find("QUEUE").expect("the label");
    assert_eq!(display_width(&shown[..label]), NAME_COLUMN, "{shown:?}");
    assert_eq!(shown.chars().nth(ROW_INSET), Some('▾'), "{shown:?}");
    assert!(shown.contains("QUEUE  3 queued"), "{shown:?}");
    let (folded, _) = header(None, false).line(40, &theme);
    assert_eq!(text(&folded).chars().nth(ROW_INSET), Some('▸'));
}

#[test]
fn more_and_the_buttons_are_small_buttons_where_their_cells_say() {
    let theme = Theme::cyber();
    let (line, cells) = header(Some((4, false)), true).line(40, &theme);
    let shown = text(&line);
    assert_eq!(display_width(&shown), 40, "{shown:?}");
    assert!(shown.ends_with(" +4 more  ⤢  —  "), "{shown:?}");
    let more = cells.more.expect("its cell");
    assert_eq!(cut(&shown, more), " +4 more ");
    let buttons: Vec<String> = cells.buttons.iter().map(|&c| cut(&shown, c)).collect();
    assert_eq!(buttons, [" ⤢ ", " — "]);
    assert!(cells.buttons.iter().all(|&(_, w)| w == 3), "icon + 2");
}

#[test]
fn without_more_the_buttons_keep_the_right_edge() {
    let theme = Theme::cyber();
    let (line, cells) = header(None, false).line(30, &theme);
    let shown = text(&line);
    assert!(shown.ends_with(" ⤢  +  "), "{shown:?}");
    assert_eq!(cells.more, None);
    assert_eq!(cells.buttons.last(), Some(&(26, 3)));
}

#[test]
fn room_after_detail_leaves_the_buttons_their_columns() {
    let h = header(None, true);
    // 4 lead + 5 label + 2 gap + 8 detail + 1 gap + 6 buttons + 1 inset.
    assert_eq!(h.room_after_detail(40), 40 - 27);
}
