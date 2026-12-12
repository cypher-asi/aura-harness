use super::*;

#[test]
fn collapsed_tool_is_one_header_line() {
    let lines = activity_lines(
        &tool(ToolStatus::Success, Some("a\nb\nc")),
        false,
        None,
        "⠋",
        80,
        &Theme::default(),
    );
    assert_eq!(texts(&lines), ["▸  Read main.rs"]);
}

#[test]
fn nested_step_is_numbered_with_its_body_under_the_label() {
    let step = tool(ToolStatus::Success, Some("fn main() {}"));
    let theme = Theme::default();
    let collapsed = activity_lines(&step, false, Some(StepNumber::new(3, 3)), "⠋", 80, &theme);
    assert_eq!(texts(&collapsed), ["   3 ▸  Read main.rs"]);
    let expanded = activity_lines(&step, true, Some(StepNumber::new(12, 12)), "⠋", 80, &theme);
    assert_eq!(texts(&expanded)[0], "   12 ▾  Read main.rs");
    assert_eq!(texts(&expanded).last().unwrap(), "         │ fn main() {}");
}

#[test]
fn numbers_in_a_group_share_one_marker_column_under_the_summary() {
    let step = tool(ToolStatus::Success, None);
    let theme = Theme::default();
    let header = text(&group_header(
        &[&step],
        GroupView::Full,
        false,
        "",
        drawn("⠋"),
        80,
        &theme,
    ));
    let row =
        |n| text(&activity_lines(&step, false, Some(StepNumber::new(n, 10)), "⠋", 80, &theme)[0]);
    assert_eq!(header, "▾  Explored main.rs");
    assert_eq!(row(9), "    9 ▸  Read main.rs");
    assert_eq!(row(10), "   10 ▸  Read main.rs");
    let label = display_width(&header[..header.find("Explored").unwrap()]);
    assert_eq!(row(10).find("10"), Some(label));
}

#[test]
fn open_thinking_without_text_says_so() {
    let step = Activity::Thinking(ThinkingStep {
        text: String::new(),
        started: None,
        duration_ms: Some(5000),
        running: false,
    });
    let theme = Theme::default();
    let one = Some(StepNumber::new(1, 1));
    let closed = activity_lines(&step, false, one, "⠋", 80, &theme);
    assert_eq!(texts(&closed), ["   1 ▸  Thought 5s"]);
    let open = activity_lines(&step, true, one, "⠋", 80, &theme);
    assert_eq!(
        texts(&open),
        [
            "   1 ▾  Thought 5s",
            "        │ the model shared no reasoning text"
        ]
    );
}

#[test]
fn records_row_under_a_thought_folds_with_a_chevron() {
    let theme = Theme::default();
    let one = Some(StepNumber::new(1, 1));
    let marks = drawn("⠋");
    assert_eq!(
        text(&records_link(false, one, marks, 80, &theme)),
        "        │ ▸  records for this turn"
    );
    assert_eq!(
        text(&records_link(true, one, marks, 80, &theme)),
        "        │ ▾  records for this turn"
    );
    assert_eq!(
        text(&records_link(false, None, marks, 80, &theme)),
        "   │ ▸  records for this turn"
    );
}

#[test]
fn listed_records_sit_under_the_records_label_cut_to_the_width() {
    let theme = Theme::default();
    let one = Some(StepNumber::new(1, 1));
    assert_eq!(
        text(&records_row("12:00:00  #7  UserPrompt", one, 80, &theme)),
        "        │    12:00:00  #7  UserPrompt"
    );
    let cut = text(&records_row(&"x".repeat(200), one, 40, &theme));
    assert!(display_width(&cut) <= 40, "{cut}");
    assert!(cut.starts_with("        │    xxx"), "{cut}");
}

/// Where `label` starts in `row`, in columns, and the cell before it.
fn label_at(row: &str, label: &str) -> (usize, Option<char>) {
    let at = row
        .find(label)
        .unwrap_or_else(|| panic!("{label:?} in {row:?}"));
    (display_width(&row[..at]), row[..at].chars().last())
}

#[test]
fn the_label_starts_one_blank_past_the_arrow_open_or_closed_running_or_not() {
    let theme = Theme::default();
    let column = crate::design::ICON_COLUMNS + crate::design::ICON_GAP;
    let step = tool(ToolStatus::Success, None);
    let running = tool(ToolStatus::Running, None);
    for hosted in [false, true] {
        let marks = Marks {
            spinner: "⠋",
            hosted,
        };
        let line = |activity: &Activity, open: bool| {
            let lines =
                super::super::activity_lines(activity, open.into(), None, marks, 80, &theme);
            text(&lines.0[0])
        };
        let group = |view: GroupView, live: bool| {
            text(&group_header(&[&step], view, live, "", marks, 80, &theme))
        };
        let rows = [
            (group(GroupView::Collapsed, false), "Explored"),
            (group(GroupView::Full, false), "Explored"),
            (group(GroupView::Collapsed, true), "Exploring"),
            (line(&step, false), "Read"),
            (line(&step, true), "Read"),
            (line(&running, false), "Read"),
            (line(&thought(5000), false), "Thought"),
            (line(&thought(5000), true), "Thought"),
        ];
        for (row, label) in rows {
            assert_eq!(
                label_at(&row, label),
                (column, Some(' ')),
                "hosted {hosted}: {row:?}"
            );
        }
    }
    let steps = text(&collapsed_steps(2, &theme));
    assert_eq!(label_at(&steps, "2 steps").0, column, "{steps:?}");
}
