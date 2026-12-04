use super::*;

#[test]
fn long_label_is_cut_to_width() {
    let activity = Activity::Tool(ToolStep {
        id: "t1".to_string(),
        name: "run_command".to_string(),
        args: format!(r#"{{"command":"{}"}}"#, "x".repeat(200)),
        status: ToolStatus::Running,
        result: None,
        retry: Some((2, 3)),
        started: None,
        duration_ms: None,
        diff: None,
        policy: None,
        awaiting_approval: false,
        live: LiveOutput::default(),
    });
    let lines = activity_lines(&activity, false, None, "⠋", 40, &Theme::default());
    let header = &texts(&lines)[0];
    assert_eq!(display_width(header), 40, "{header}");
    assert!(header.starts_with("  ⠋ Ran xxx"), "{header}");
    assert!(header.ends_with("… · retrying (2/3)"), "{header}");
}

#[test]
fn streaming_write_shows_its_file_and_size() {
    let args = format!(
        r#"{{"path":"web/index.html","content":"{}"#,
        "x".repeat(3000)
    );
    let step = tool_step("write_file", &args, ToolStatus::Running, None);
    let lines = activity_lines(&step, false, None, "⠋", 80, &Theme::default());
    assert_eq!(texts(&lines), ["  ⠋ Wrote index.html · 2 KB"]);

    let done = tool_step(
        "write_file",
        r#"{"path":"web/index.html","content":"x"}"#,
        ToolStatus::Running,
        None,
    );
    let lines = activity_lines(&done, false, None, "⠋", 80, &Theme::default());
    assert_eq!(texts(&lines), ["  ⠋ Wrote index.html"]);
}

#[test]
fn finished_tool_keeps_how_long_it_took() {
    let mut step = tool_step(
        "write_file",
        r#"{"path":"src/types.ts","content":"x"}"#,
        ToolStatus::Success,
        None,
    );
    if let Activity::Tool(tool) = &mut step {
        tool.duration_ms = Some(28_400);
    }
    let lines = activity_lines(
        &step,
        false,
        Some(StepNumber::new(2, 2)),
        "⠋",
        80,
        &Theme::default(),
    );
    assert_eq!(texts(&lines), ["    2 ▸ Wrote types.ts · 28s"]);
}

#[test]
fn group_header_counts_what_the_steps_did() {
    let read = |path: &str| {
        tool_step(
            "read_file",
            &format!(r#"{{"path":"{path}"}}"#),
            ToolStatus::Success,
            None,
        )
    };
    let search = tool_step(
        "search_code",
        r#"{"pattern":"x"}"#,
        ToolStatus::Success,
        None,
    );
    let failed = tool_step(
        "run_command",
        r#"{"command":"ls"}"#,
        ToolStatus::Error,
        None,
    );
    let steps = [
        thought(500),
        read("a.rs"),
        read("b.rs"),
        read("a.rs"),
        search.clone(),
        search,
        failed,
    ];
    let steps: Vec<&Activity> = steps.iter().collect();
    let theme = Theme::default();

    let spin = drawn("⠹");
    let done = group_header(&steps, GroupView::Collapsed, false, "", spin, 80, &theme);
    assert_eq!(
        text(&done),
        "  ▸ Explored 2 files, 2 searches, ran 1 command · 1 failed"
    );
    let live = group_header(
        &steps[..2],
        GroupView::Full,
        true,
        " · step 2 · 9s",
        spin,
        80,
        &theme,
    );
    assert_eq!(text(&live), "  ⠹ Exploring a.rs · step 2 · 9s");
    let open = group_header(&steps[..2], GroupView::Full, false, "", spin, 80, &theme);
    assert_eq!(text(&open), "  ▾ Explored a.rs");
}

#[test]
fn what_a_step_or_group_is_reads_in_the_first_tier_and_its_progress_in_the_second() {
    let theme = Theme::default();
    let fg = |line: &Line<'_>, needle: &str| {
        line.spans
            .iter()
            .find(|span| span.content.contains(needle))
            .and_then(|span| span.style.fg)
    };
    let read = tool_step("read_file", r#"{"path":"a.rs"}"#, ToolStatus::Success, None);
    let live = group_header(
        &[&read],
        GroupView::Full,
        true,
        " · step 2 · 9s",
        drawn("⠹"),
        80,
        &theme,
    );
    assert_eq!(fg(&live, "Exploring a.rs"), Some(theme.colors.list_primary));
    assert_eq!(fg(&live, "step 2"), Some(theme.colors.list_secondary));
    let steps = collapsed_steps(5, &theme);
    assert_eq!(fg(&steps, "5 steps"), Some(theme.colors.list_secondary));

    let mut wrote = tool_step(
        "write_file",
        r#"{"path":"src/types.ts","content":"x"}"#,
        ToolStatus::Success,
        None,
    );
    if let Activity::Tool(tool) = &mut wrote {
        tool.duration_ms = Some(28_400);
    }
    let lines = activity_lines(&wrote, false, None, "⠋", 80, &theme);
    assert_eq!(
        fg(&lines[0], "Wrote types.ts"),
        Some(theme.colors.list_primary)
    );
    assert_eq!(fg(&lines[0], "28s"), Some(theme.colors.list_secondary));
}

#[test]
fn collapsed_steps_counts_the_steps() {
    let theme = Theme::default();
    assert_eq!(text(&collapsed_steps(5, &theme)), "    5 steps");
}

#[test]
fn group_of_thinking_sums_its_time() {
    let steps = [thought(3000), thought(9000)];
    let steps: Vec<&Activity> = steps.iter().collect();
    let header = group_header(
        &steps,
        GroupView::Collapsed,
        false,
        "",
        drawn("⠹"),
        80,
        &Theme::default(),
    );
    assert_eq!(text(&header), "  ▸ Thought 12s");
}

#[test]
fn hosted_group_and_step_chevrons_take_the_drawn_glyphs_columns() {
    use crate::Icon;
    let theme = Theme::default();
    let step = tool(ToolStatus::Success, None);
    let hosted = Marks {
        spinner: "⠋",
        hosted: true,
    };
    for (open, icon, glyph) in [(true, Icon::FoldOpen, "▾"), (false, Icon::FoldClosed, "▸")] {
        let view = if open {
            GroupView::Full
        } else {
            GroupView::Collapsed
        };
        let header = |marks| text(&group_header(&[&step], view, false, "", marks, 80, &theme));
        let (plain, icons) = (header(drawn("⠋")), header(hosted));
        assert_eq!(icons, plain.replacen(glyph, icon.hosted(), 1));
        assert_eq!(display_width(&icons), display_width(&plain));

        let number = Some(StepNumber::new(3, 3));
        let row = |marks| {
            let (lines, _) =
                super::super::activity_lines(&step, open.into(), number, marks, 80, &theme);
            text(&lines[0])
        };
        let (plain, icons) = (row(drawn("⠋")), row(hosted));
        assert!(plain.contains(glyph), "{plain}");
        assert_eq!(icons, plain.replacen(glyph, icon.hosted(), 1));
        assert_eq!(display_width(&icons), display_width(&plain));
    }
}
