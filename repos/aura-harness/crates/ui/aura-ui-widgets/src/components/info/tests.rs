use super::*;
use crate::design;
use ratatui::style::Modifier;

fn text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

fn span<'a>(line: &'a Line<'_>, content: &str) -> &'a Span<'a> {
    line.spans
        .iter()
        .find(|span| span.content.trim() == content)
        .unwrap_or_else(|| panic!("no {content:?} in {:?}", text(line)))
}

#[test]
fn a_section_title_is_gray_regular_and_flush_left() {
    let theme = Theme::cyber();
    let mut info = Info::new(40, &theme);
    info.section("STATUS", Some("2/12"));
    let lines = info.into_lines();
    assert_eq!(lines.len(), 1, "no blank row above the first section");
    assert_eq!(text(&lines[0]), "STATUS  2/12");
    let title = span(&lines[0], "STATUS");
    assert_eq!(title.style.fg, Some(theme.colors.text));
    assert!(!title.style.add_modifier.contains(Modifier::BOLD));
    assert_eq!(span(&lines[0], "2/12").style.fg, Some(theme.colors.muted));
}

#[test]
fn every_later_section_follows_one_blank_row() {
    let theme = Theme::cyber();
    let mut info = Info::new(40, &theme);
    info.title("boxd");
    info.section("MACHINE", None);
    info.fact("Region", "fra", Value::Plain);
    info.section("COST", None);
    let rows: Vec<String> = info.into_lines().iter().map(text).collect();
    assert_eq!(rows, ["boxd", "", "MACHINE", "  Region    fra", "", "COST"]);
}

#[test]
fn a_fact_pads_its_label_and_cuts_its_value() {
    let theme = Theme::cyber();
    let mut info = Info::new(20, &theme);
    info.fact("Region", "frankfurt-am-main", Value::Plain);
    info.fact("A long label", "x", Value::Plain);
    let lines = info.into_lines();
    assert_eq!(text(&lines[0]), "  Region    frankfu…");
    assert_eq!(text(&lines[1]), "  A long l… x", "a space after the label");
    assert_eq!(span(&lines[0], "Region").style.fg, Some(theme.colors.muted));
}

#[test]
fn a_wide_label_column_and_wrapped_values_keep_the_column() {
    let theme = Theme::cyber();
    let mut info = Info::new(24, &theme).label_width(14).wrap_values();
    info.fact("Context hash", &"ab".repeat(8), Value::Quiet);
    info.fact("Agent id", "", Value::Plain);
    let lines = info.into_lines();
    let rows: Vec<String> = lines.iter().map(text).collect();
    assert_eq!(
        rows,
        [
            "  Context hash  abababab",
            "                abababab",
            "  Agent id      —",
        ]
    );
    assert_eq!(span(&lines[2], "—").style.fg, Some(theme.colors.muted));
}

#[test]
fn values_are_plain_unless_flagged_quiet_or_failed() {
    let theme = Theme::cyber();
    let mut info = Info::new(40, &theme);
    for (value, kind) in [
        ("ask", Value::Plain),
        ("yolo", Value::Flag),
        ("0123abcd", Value::Quiet),
        ("denied", Value::Error),
    ] {
        info.fact("x", value, kind);
    }
    let colors: Vec<_> = info
        .into_lines()
        .iter()
        .map(|line| line.spans.last().and_then(|span| span.style.fg))
        .collect();
    let c = &theme.colors;
    assert_eq!(
        colors,
        [Some(c.text), Some(c.success), Some(c.muted), Some(c.error)]
    );
    assert_eq!(Value::flag_if(true), Value::Flag);
    assert_eq!(Value::flag_if(false), Value::Plain);
}

#[test]
fn a_side_panels_document_reads_in_the_lists_first_tier_and_keeps_its_meta() {
    let theme = Theme::cyber();
    let mut info = Info::new(40, &theme).side_panel();
    info.title("boxd");
    info.section("MACHINE", Some("1 near full"));
    info.fact("Region", "fra", Value::Plain);
    info.fact("Id", "0123abcd", Value::Quiet);
    info.fact("Status", "denied", Value::Error);
    info.item("cargo test", None);
    let lines = info.into_lines();
    let c = &theme.colors;
    for (row, word) in [(0, "boxd"), (2, "MACHINE"), (3, "fra"), (6, "cargo test")] {
        assert_eq!(
            span(&lines[row], word).style.fg,
            Some(c.list_primary),
            "{word}"
        );
    }
    let meta = [
        (2, "1 near full", c.muted),
        (3, "Region", c.muted),
        (4, "0123abcd", c.muted),
        (5, "denied", c.error),
    ];
    for (row, word, color) in meta {
        assert_eq!(span(&lines[row], word).style.fg, Some(color), "{word}");
    }
}

#[test]
fn a_bar_fills_in_the_accent() {
    let theme = Theme::cyber();
    let mut info = Info::new(60, &theme);
    info.bar("Disk", 91, "91 GiB of 100 GiB", Value::Flag);
    let lines = info.into_lines();
    assert_eq!(text(&lines[0]), "  Disk      ██████████ 91 GiB of 100 GiB");
    assert_eq!(
        span(&lines[0], "██████████").style.fg,
        Some(theme.colors.success)
    );
    let mut info = Info::new(60, &theme);
    info.bar("CPU", 37, "37%", Value::Plain);
    let lines = info.into_lines();
    assert_eq!(text(&lines[0]), "  CPU       ████░░░░░░ 37%");
    assert_eq!(span(&lines[0], "░░░░░░").style.fg, Some(theme.colors.faint));
}

#[test]
fn a_marked_item_colors_only_its_glyph() {
    let theme = Theme::cyber();
    let mut info = Info::new(40, &theme);
    info.marked(("✓", theme.colors.success), ("read", 6), "on   rule");
    let lines = info.into_lines();
    assert_eq!(text(&lines[0]), "  ✓ read    on   rule");
    assert_eq!(span(&lines[0], "✓").style.fg, Some(theme.colors.success));
    assert_eq!(span(&lines[0], "read").style.fg, Some(theme.colors.text));
    assert_eq!(
        span(&lines[0], "on   rule").style.fg,
        Some(theme.colors.muted)
    );
}

#[test]
fn items_and_prose_are_indented_and_lists_say_none() {
    let theme = Theme::cyber();
    let mut info = Info::new(16, &theme);
    info.items(&[]);
    info.item("Zode", Some("~/code/zode"));
    info.text("SpawnAgent, ControlAgent, ReadAgent", Value::Plain);
    let rows: Vec<String> = info.into_lines().iter().map(text).collect();
    assert_eq!(
        rows,
        [
            "  none",
            "  Zode  ~/code/…",
            "  SpawnAgent,",
            "  ControlAgent,",
            "  ReadAgent",
        ]
    );
}

#[test]
fn actions_follow_a_blank_row() {
    let theme = Theme::cyber();
    let mut info = Info::new(40, &theme);
    info.status("● ready");
    info.actions(&[('p', "pull changes"), ('s', "sleep")]);
    let lines = info.into_lines();
    assert_eq!(text(&lines[2]), "[p] pull changes  [s] sleep");
    assert_eq!(span(&lines[2], "[p]").style.fg, Some(theme.colors.primary));
    assert_eq!(span(&lines[2], "sleep").style.fg, Some(theme.colors.muted));
    assert_eq!(
        span(&lines[0], "● ready").style.fg,
        Some(theme.colors.success)
    );
}

#[test]
fn a_cut_line_keeps_its_spacing_and_loses_its_breaks() {
    assert_eq!(truncate_line("on   rule", 20), "on   rule");
    assert_eq!(truncate_line("one\ntwo  ", 20), "one two");
    assert_eq!(truncate_line("↑↓ scroll  ⇧←→ tabs", 12), "↑↓ scroll  …");
    assert_eq!(truncate_line("abc", 0), "");
}

#[test]
fn words_longer_than_a_line_are_broken_at_its_edge() {
    assert_eq!(wrap("abcdefgh ij", 3), ["abc", "def", "gh", "ij"]);
    assert_eq!(wrap("", 3), Vec::<String>::new());
}

#[test]
fn a_marked_section_colors_only_its_dot() {
    let theme = Theme::cyber();
    let mut info = Info::new(40, &theme);
    info.item("before", None);
    info.marked_section(StatusDot::Failed, "FAILED", Some("a1b2c3d"));
    let lines = info.into_lines();
    assert!(text(&lines[1]).is_empty(), "a blank row before it");
    assert_eq!(text(&lines[2]), "● FAILED  a1b2c3d");
    assert_eq!(span(&lines[2], "●").style.fg, Some(theme.colors.error));
    let title = span(&lines[2], "FAILED");
    assert_eq!(title.style.fg, Some(theme.colors.list_primary));
    assert!(lines[2]
        .spans
        .iter()
        .all(|span| !span.style.add_modifier.contains(Modifier::BOLD)));
}

#[test]
fn a_link_is_an_indented_plain_line_whose_index_comes_back() {
    let theme = Theme::cyber();
    let mut info = Info::new(20, &theme);
    info.section("BRANCH", None);
    let at = info.link("aura/a-very-long-branch-name", true);
    assert_eq!(info.line_count(), 2);
    let plain = info.link("aura/x", false);
    let lines = info.into_lines();
    assert!(
        !lines[plain].spans[1]
            .style
            .add_modifier
            .contains(Modifier::UNDERLINED),
        "underlined only on hover"
    );
    assert_eq!(at, 1);
    assert!(
        text(&lines[at]).starts_with("  aura/"),
        "{:?}",
        text(&lines[at])
    );
    assert!(text(&lines[at]).ends_with('…'));
    let link = &lines[at].spans[1];
    assert_eq!(link.style.fg, Some(theme.colors.text));
    assert!(link.style.add_modifier.contains(Modifier::UNDERLINED));
    assert!(!link.style.add_modifier.contains(Modifier::BOLD));
}

#[test]
fn a_link_fact_is_one_plain_line_underlined_on_hover_whose_index_comes_back() {
    let theme = Theme::cyber();
    let mut info = Info::new(18, &theme).wrap_values();
    info.section("MERGE", None);
    let at = info.link_fact("PR", "https://github.com/owner/repo/pull/12", true);
    let plain = info.link_fact("PR", "#12", false);
    assert_eq!(
        info.line_count(),
        3,
        "one line each, even under wrap_values"
    );
    let lines = info.into_lines();
    assert_eq!(at, 1);
    let underlined = |line: &ratatui::text::Line<'_>| {
        line.spans
            .last()
            .is_some_and(|span| span.style.add_modifier.contains(Modifier::UNDERLINED))
    };
    assert!(underlined(&lines[at]));
    assert!(!underlined(&lines[plain]));
    assert!(
        text(&lines[plain]).starts_with("  PR"),
        "{:?}",
        text(&lines[plain])
    );
    assert!(
        text(&lines[at]).chars().count() <= 18,
        "cut to fit: {:?}",
        text(&lines[at])
    );
}

#[test]
fn an_agent_link_fact_lights_in_the_accent_only_on_hover() {
    let theme = Theme::cyber();
    let mut info = Info::new(40, &theme);
    let rest = info.agent_link_fact("Agent", "RUS201", false);
    let lit = info.agent_link_fact("Agent", "RUS201", true);
    let lines = info.into_lines();
    let value = |at: usize| lines[at].spans.last().unwrap().style;
    assert_eq!(value(rest).fg, Some(theme.colors.text));
    assert!(!value(rest).add_modifier.contains(Modifier::UNDERLINED));
    assert_eq!(value(lit).fg, Some(theme.colors.success));
    assert!(value(lit).add_modifier.contains(Modifier::UNDERLINED));
    assert!(!value(lit).add_modifier.contains(Modifier::BOLD));
}

#[test]
fn buttons_follow_a_blank_row_as_many_to_a_line_as_fit() {
    let theme = Theme::cyber();
    let mut info = Info::new(30, &theme);
    info.title("boxd");
    let spots = info.buttons(&[("pull changes", false), ("sleep", true), ("restart", false)]);
    let lines = info.into_lines();
    let rows: Vec<String> = lines.iter().map(text).collect();
    assert_eq!(rows, ["boxd", "", " pull changes   sleep ", " restart "]);
    assert_eq!(spots, [(2, 0, 14), (2, 15, 7), (3, 0, 9)]);
    let (rest, lit) = (span(&lines[2], "pull changes"), span(&lines[2], "sleep"));
    assert_eq!(
        (rest.style.fg, rest.style.bg),
        (Some(theme.colors.muted), None),
        "a button at rest"
    );
    assert_eq!(lit.style.fg, Some(theme.colors.list_primary));
    assert_eq!(lit.style.bg, Some(theme.colors.surface_hover));
}

#[test]
fn list_headings_are_capitals_in_the_heading_gray_in_the_facts_column() {
    let theme = Theme::cyber();
    let mut info = Info::new(40, &theme).side_panel().list_headings();
    info.title("boxd");
    info.section("Machine", Some("fra"));
    info.fact("Region", "fra", Value::Plain);
    info.section("COST", None);
    info.item("now", None);
    info.marked_section(StatusDot::Ok, "MERGED", None);
    let spots = info.buttons(&[("sleep", false)]);
    let lines = info.into_lines();
    let rows: Vec<String> = lines.iter().map(text).collect();
    assert_eq!(rows[1], "  MACHINE  fra");
    assert!(rows[2].starts_with("  Region"), "{rows:?}");
    assert_eq!(rows[3], "  COST", "no blank row after a section's facts");
    assert!(rows[4].starts_with("  now"), "{rows:?}");
    assert!(rows[5].ends_with(" MERGED"), "no blank row: {rows:?}");
    assert!(
        rows.iter().all(|row| !row.is_empty()),
        "no blank rows: {rows:?}"
    );
    let title = span(&lines[1], "MACHINE");
    assert_eq!(title.style, design::heading_text(&theme));
    assert_eq!(span(&lines[1], "fra").style.fg, Some(theme.colors.muted));
    let label_column = INDENT.len();
    assert_eq!(rows[6].find("sleep"), Some(label_column), "{:?}", rows[6]);
    assert_eq!(spots, [(6, 1, 7)]);
}

fn every_block(info: &mut Info<'_>) {
    info.title("boxd · aura-re36-3f9c");
    info.status("● ready");
    info.note("a muted remark long enough that it wraps onto a second line");
    info.section("MACHINE", Some("fra"));
    info.fact("Region", "", Value::Plain);
    info.fact(
        "Image",
        "a value long enough to wrap under itself twice over",
        Value::Flag,
    );
    info.bar("Disk", 91, "91%", Value::Flag);
    info.marked_section(StatusDot::Ok, "MERGED", Some("a1b2c3d"));
    info.link("open the channel", true);
    info.link_fact("Project", "aura", false);
    info.agent_link_fact("Agent", "RUS201", true);
    info.items(&[]);
    info.item("`cargo test`", Some("commands"));
    info.text("one paragraph\n\nand another", Value::Quiet);
    info.marked(("✓", Color::Green), ("read_file", 12), "per tool");
    info.indented([Line::from("drawn elsewhere")]);
    info.blank();
    info.actions(&[('p', "pull changes"), ('s', "sleep")]);
    info.buttons(&[("pull changes", true)]);
}

#[test]
fn a_document_laid_out_again_makes_the_same_lines() {
    let theme = Theme::cyber();
    let made = |width: usize| {
        let info = |headed: bool| {
            let info = Info::new(width, &theme)
                .side_panel()
                .label_width(12)
                .wrap_values();
            if headed {
                info.list_headings()
            } else {
                info
            }
        };
        [false, true].map(|headed| {
            let (mut lines, mut doc) = (info(headed), info(headed));
            every_block(&mut lines);
            every_block(&mut doc);
            (lines.into_lines(), doc.into_doc())
        })
    };
    for width in [24, 40, 80] {
        for (lines, doc) in made(width) {
            assert_eq!(doc.lines(width, &theme), lines, "{width} columns");
        }
    }
    let [(_, doc), (_, headed)] = made(40);
    assert!(headed.list_headings && !doc.list_headings);
    let blanks = doc
        .blocks
        .iter()
        .filter(|block| **block == InfoBlock::Blank);
    assert_eq!(blanks.count(), 1, "only the blank asked for is a block");
    assert!((doc.side_panel, doc.wrap_values, doc.label_width) == (true, true, 12));
}
