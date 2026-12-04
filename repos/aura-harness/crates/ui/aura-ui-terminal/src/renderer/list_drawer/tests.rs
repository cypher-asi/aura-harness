use super::*;
use crate::design::BUTTON_GAP;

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
    toggled(
        more.map(|(hidden, hovered)| (Toggle::More(hidden), hovered)),
        open,
    )
}

fn toggled(more: Option<(Toggle, bool)>, open: bool) -> Header {
    Header {
        label: "Queue",
        open,
        detail: vec![Span::raw("3 queued")],
        more,
        buttons: vec![icon_button(Icon::Maximize, false), fold_button(open, false)],
        hosted: false,
        hovered: false,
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
    assert!(shown.ends_with(" +4 more   ⤢   —  "), "{shown:?}");
    let more = cells.more.expect("its cell");
    assert_eq!(cut(&shown, more), " +4 more ");
    let buttons: Vec<String> = cells.buttons.iter().map(|&c| cut(&shown, c)).collect();
    assert_eq!(buttons, [" ⤢ ", " — "]);
    assert!(cells.buttons.iter().all(|&(_, w)| w == 3), "icon + 2");
    let starts: Vec<u16> = [more].iter().chain(&cells.buttons).map(|c| c.0).collect();
    let ends: Vec<u16> = [more]
        .iter()
        .chain(&cells.buttons)
        .map(|c| c.0 + c.1)
        .collect();
    for (end, next) in ends.iter().zip(&starts[1..]) {
        assert_eq!(usize::from(next - end), BUTTON_GAP, "{cells:?}");
    }
}

#[test]
fn without_more_the_buttons_keep_the_right_edge() {
    let theme = Theme::cyber();
    let (line, cells) = header(None, false).line(30, &theme);
    let shown = text(&line);
    assert!(shown.ends_with(" ⤢   +  "), "{shown:?}");
    assert_eq!(cells.more, None);
    assert_eq!(cells.buttons.last(), Some(&(26, 3)));
}

#[test]
fn less_takes_the_cell_more_had_centred_in_it() {
    let theme = Theme::cyber();
    let (more_line, more_cells) = header(Some((4, false)), true).line(40, &theme);
    for hovered in [false, true] {
        let (line, cells) = toggled(Some((Toggle::Less(4), hovered)), true).line(40, &theme);
        let shown = text(&line);
        assert_eq!(cells, more_cells, "the same cells, buttons and all");
        assert_eq!(cut(&shown, cells.more.expect("its cell")), "  less   ");
        let more = text(&more_line);
        assert_eq!(
            shown.replace("  less   ", " +4 more "),
            more,
            "only the label changed"
        );
    }
    let (lit, _) = toggled(Some((Toggle::Less(4), true)), true).line(40, &theme);
    let less = lit.spans.iter().find(|s| s.content.contains(LESS)).unwrap();
    let at_rest = more_line
        .spans
        .iter()
        .find(|s| s.content.contains("+4 more"))
        .unwrap();
    assert_ne!(less.style, at_rest.style, "lit under the pointer");
}

#[test]
fn room_after_detail_leaves_the_buttons_their_columns() {
    let h = header(None, true);
    // 4 lead + 5 label + 2 gap + 8 detail + 1 gap + 6 buttons + 1
    // between them + 1 inset.
    assert_eq!(h.room_after_detail(40), 40 - 28);
}

#[test]
fn a_hovered_header_fills_its_row_as_every_hovered_heading() {
    let theme = Theme::cyber();
    let hover = theme.colors.surface_hover;
    let (plain, _) = header(Some((3, false)), true).line(40, &theme);
    assert!(plain.spans.iter().all(|span| span.style.bg != Some(hover)));
    let lit = Header {
        hovered: true,
        ..header(Some((3, false)), true)
    };
    let (line, _) = lit.line(40, &theme);
    assert_eq!(display_width(&text(&line)), 40);
    assert!(
        line.spans.iter().all(|span| span.style.bg.is_some()),
        "every cell filled: {line:?}"
    );
    assert_eq!(
        line.spans.first().and_then(|span| span.style.bg),
        Some(hover)
    );
    assert_eq!(
        line.spans.last().and_then(|span| span.style.bg),
        Some(hover)
    );
}
