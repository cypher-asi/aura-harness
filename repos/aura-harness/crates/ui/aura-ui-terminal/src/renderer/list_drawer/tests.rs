use super::*;

fn text(line: &Line<'_>) -> String {
    line.spans.iter().map(|s| s.content.as_ref()).collect()
}

#[test]
fn more_sits_right_aligned_before_the_buttons() {
    let theme = Theme::cyber();
    let header = Header {
        lead: vec![Span::raw("  ⬢ 3 queued")],
        more: Some((4, false)),
        buttons: &[("⤢", theme.colors.muted), ("—", theme.colors.muted)],
    };
    let (line, cells) = header.line(40, &theme);
    let shown = text(&line);
    assert_eq!(display_width(&shown), 40, "{shown:?}");
    assert!(shown.ends_with("+4 more  ⤢ —  "), "{shown:?}");
    let (x, w) = cells.more.expect("its cell");
    let cut: String = shown
        .chars()
        .skip(usize::from(x))
        .take(usize::from(w))
        .collect();
    assert_eq!(cut, "+4 more");
    let buttons: Vec<char> = cells
        .buttons
        .iter()
        .map(|&x| shown.chars().nth(usize::from(x)).unwrap())
        .collect();
    assert_eq!(buttons, ['⤢', '—']);
}

#[test]
fn without_more_the_buttons_keep_the_right_edge() {
    let theme = Theme::cyber();
    let header = Header {
        lead: vec![Span::raw("  2 queued")],
        more: None,
        buttons: &[("—", theme.colors.muted)],
    };
    let (line, cells) = header.line(30, &theme);
    let shown = text(&line);
    assert!(shown.ends_with("—  "), "{shown:?}");
    assert_eq!(cells.more, None);
}
