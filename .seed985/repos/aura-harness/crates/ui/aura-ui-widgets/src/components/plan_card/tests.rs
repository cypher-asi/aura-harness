use super::*;
use crate::components::Activity;
use ratatui::style::Color;

fn step(args: &str, status: ToolStatus) -> ToolStep {
    let Activity::Tool(mut step) = Activity::tool("t1", PLAN_TOOL, args) else {
        unreachable!("a tool call")
    };
    step.status = status;
    step
}

fn text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

const ARGS: &str = r#"{"name":"Scale aura to thousands of agents","overview":"o"}"#;

#[test]
fn a_running_call_is_creating_and_a_saved_one_created() {
    let creating = PlanCard::of(&step(ARGS, ToolStatus::Running)).unwrap();
    assert_eq!(creating.state, PlanCardState::Creating);
    assert_eq!(creating.label(), "Creating plan...");
    assert_eq!(creating.title, "Scale aura to thousands of agents");
    let created = PlanCard::of(&step(ARGS, ToolStatus::Success)).unwrap();
    assert_eq!(created.state, PlanCardState::Created);
    assert_eq!(created.label(), "Created Plan");
}

#[test]
fn a_failed_or_denied_call_or_another_tool_is_no_card() {
    assert_eq!(PlanCard::of(&step(ARGS, ToolStatus::Error)), None);
    assert_eq!(PlanCard::of(&step(ARGS, ToolStatus::Denied)), None);
    let mut other = step(ARGS, ToolStatus::Success);
    other.name = "read_file".to_string();
    assert_eq!(PlanCard::of(&other), None);
}

#[test]
fn the_title_shows_once_its_argument_has_arrived() {
    let early = PlanCard::of(&step(r#"{"name":"Scale au"#, ToolStatus::Running)).unwrap();
    assert_eq!(early.title, "");
    let arrived = "{\"name\":\"Scale aura\",\"plan\":\"## Why";
    let card = PlanCard::of(&step(arrived, ToolStatus::Running)).unwrap();
    assert_eq!(card.title, "Scale aura");
}

#[test]
fn a_card_is_a_rounded_box_of_its_label_over_its_title_and_a_chevron() {
    let theme = Theme::default();
    let card = PlanCard::of(&step(ARGS, ToolStatus::Success)).unwrap();
    let lines = card.lines(50, &theme, (None, false));
    assert_eq!(lines.len(), PLAN_CARD_ROWS);
    let rows: Vec<String> = lines.iter().map(text).collect();
    for row in &rows {
        assert_eq!(row.width(), 50, "{row:?}");
    }
    assert!(rows[0].starts_with('╭') && rows[0].ends_with('╮'));
    assert!(rows[3].starts_with('╰') && rows[3].ends_with('╯'));
    assert!(rows[1].starts_with("│ Created Plan "), "{:?}", rows[1]);
    assert!(rows[2].starts_with("│ Scale aura to thousands of agents"));
    assert!(rows[2].ends_with("› │"), "{:?}", rows[2]);
    let inside = &lines[1].spans[1..lines[1].spans.len() - 1];
    assert!(inside
        .iter()
        .all(|span| span.style.bg == Some(card_fill(&theme))));
    assert_eq!(lines[0].spans[0].style.fg, Some(card_border(&theme)));
    assert_eq!(lines[1].spans[2].style.fg, Some(theme.colors.muted));
}

#[test]
fn a_long_title_is_cut_and_the_chevron_keeps_its_place() {
    let theme = Theme::default();
    let card = PlanCard {
        title: "word ".repeat(40),
        ..PlanCard::of(&step(ARGS, ToolStatus::Success)).unwrap()
    };
    let row = text(&card.lines(30, &theme, (None, false))[2]);
    assert_eq!(row.width(), 30);
    assert!(row.contains('…'), "{row:?}");
    assert!(row.ends_with("› │"), "{row:?}");
}

#[test]
fn only_a_plan_being_written_shimmers() {
    let theme = Theme::default();
    let creating = PlanCard::of(&step(ARGS, ToolStatus::Running)).unwrap();
    let still = creating.lines(40, &theme, (None, false));
    let swept = creating.lines(40, &theme, (Some(3), false));
    assert_eq!(text(&still[1]), text(&swept[1]), "the same words");
    assert!(
        swept[1].spans.len() > still[1].spans.len(),
        "the band splits it"
    );
    let created = PlanCard {
        state: PlanCardState::Created,
        ..creating
    };
    assert_eq!(
        created.lines(40, &theme, (Some(3), false))[1],
        created.lines(40, &theme, (None, false))[1]
    );
}

#[test]
fn a_lit_card_takes_the_hover_fill_and_its_chevron_the_item_gray() {
    let theme = Theme::default();
    let card = PlanCard::of(&step(ARGS, ToolStatus::Success)).unwrap();
    let mut row = card.lines(40, &theme, (None, false))[2].clone();
    PlanCard::light(&mut row, &theme);
    assert!(row
        .spans
        .iter()
        .all(|span| span.style.bg != Some(card_fill(&theme))));
    assert!(row
        .spans
        .iter()
        .any(|span| span.style.bg == Some(card_hover(&theme))));
    let chevron = row
        .spans
        .iter()
        .find(|span| span.content.starts_with('›'))
        .unwrap();
    assert_eq!(chevron.style.fg, Some(theme.colors.list_primary));
    assert_ne!(chevron.style.fg, Some(Color::Reset));
}

#[test]
fn a_hosted_chevron_is_the_front_ends_icon_in_the_same_columns() {
    let theme = Theme::default();
    let card = PlanCard::of(&step(ARGS, ToolStatus::Success)).unwrap();
    let row = text(&card.lines(40, &theme, (None, true))[2]);
    assert!(row.contains(Icon::Submenu.glyph(true)), "{row:?}");
    let open = PlanCard { open: true, ..card };
    let row = text(&open.lines(40, &theme, (None, true))[2]);
    assert!(row.contains(Icon::FoldOpen.glyph(true)), "{row:?}");
}

const FULL: &str = r#"{"name":"Scale","overview":"Many agents\nat once.","todos":[{"id":"a","content":"Shard the store"},{"id":"b","content":"Split  the hub"}]}"#;

#[test]
fn a_card_reads_its_overview_and_to_dos_and_starts_folded() {
    let card = PlanCard::of(&step(FULL, ToolStatus::Success)).unwrap();
    assert_eq!(card.overview, "Many agents at once.");
    let todos: Vec<&str> = card
        .todos
        .iter()
        .map(|todo| todo.content.as_str())
        .collect();
    assert_eq!(todos, ["Shard the store", "Split the hub"]);
    assert!(!card.open, "the chat opens it");
    assert!(PlanCard::is_card(&step(FULL, ToolStatus::Running)));
    assert!(!PlanCard::is_card(&step(FULL, ToolStatus::Error)));
}

#[test]
fn a_folded_card_keeps_its_four_rows_and_points_right() {
    let theme = Theme::default();
    let card = PlanCard::of(&step(FULL, ToolStatus::Success)).unwrap();
    let rows: Vec<String> = card
        .lines(40, &theme, (None, false))
        .iter()
        .map(text)
        .collect();
    assert_eq!(rows.len(), PLAN_CARD_ROWS);
    assert!(rows[2].ends_with("› │"), "{:?}", rows[2]);
    assert!(!rows.iter().any(|row| row.contains("Shard")));
}

#[test]
fn an_open_card_shows_its_overview_and_to_dos_inside_its_box_and_points_down() {
    let theme = Theme::default();
    let card = PlanCard {
        open: true,
        ..PlanCard::of(&step(FULL, ToolStatus::Success)).unwrap()
    };
    let lines = card.lines(24, &theme, (None, false));
    let rows: Vec<String> = lines.iter().map(text).collect();
    assert_eq!(
        rows[3..rows.len() - 1],
        [
            "│                      │",
            "│ Many agents at once. │",
            "│                      │",
            "│ ☐  Shard the store   │",
            "│ ☐  Split the hub     │",
        ],
        "{rows:#?}"
    );
    assert!(rows[2].ends_with("▾ │"), "{:?}", rows[2]);
    assert!(rows.last().unwrap().starts_with('╰'));
    for row in &rows {
        assert_eq!(row.width(), 24, "{row:?}");
    }
    let inside = &lines[4].spans[1..lines[4].spans.len() - 1];
    assert!(inside
        .iter()
        .all(|span| span.style.bg == Some(card_fill(&theme))));
}

#[test]
fn an_open_card_wraps_its_overview_and_its_to_dos_under_their_words() {
    let theme = Theme::default();
    let card = PlanCard {
        overview: "word ".repeat(12),
        todos: vec![PlanCardTodo::new(&"todo ".repeat(5))],
        open: true,
        ..PlanCard::of(&step(FULL, ToolStatus::Success)).unwrap()
    };
    let rows: Vec<String> = card
        .lines(22, &theme, (None, false))
        .iter()
        .map(text)
        .collect();
    for row in &rows {
        assert_eq!(row.width(), 22, "{row:?}");
    }
    let todo = rows.iter().position(|row| row.contains('☐')).unwrap();
    assert_eq!(
        rows[todo..rows.len() - 1],
        ["│ ☐  todo todo todo  │", "│    todo todo       │",],
        "{rows:#?}"
    );
    let text_column = |row: &str| row.chars().skip(1).position(|c| c == 't');
    assert_eq!(text_column(&rows[todo]), text_column(&rows[todo + 1]));
}

#[test]
fn a_phased_card_lists_its_to_dos_under_bold_headers_a_blank_apart() {
    let theme = Theme::default();
    let args = r#"{"name":"P","overview":"Why.","todos":[{"id":"a","content":"Rotate"},{"id":"b","content":"Phase 3: Handshake","status":"completed"}]}"#;
    let card = PlanCard {
        open: true,
        ..PlanCard::of(&step(args, ToolStatus::Success)).unwrap()
    };
    let lines = card.lines(24, &theme, (None, false));
    let rows: Vec<String> = lines.iter().map(text).collect();
    assert_eq!(
        rows[3..rows.len() - 1],
        [
            "│                      │",
            "│ Why.                 │",
            "│                      │",
            "│ Phase 2              │",
            "│ ☐  Rotate            │",
            "│                      │",
            "│ Phase 3              │",
            "│ ●  Handshake         │",
        ],
        "{rows:#?}"
    );
    let header = (lines[6].spans.iter()).find(|span| span.content.contains("Phase 2"));
    assert!(header.unwrap().style.add_modifier.contains(Modifier::BOLD));
    let done = (lines[10].spans.iter()).find(|span| span.content.contains('●'));
    assert_eq!(done.unwrap().style.fg, Some(theme.colors.success));
    let new = (lines[7].spans.iter()).find(|span| span.content.contains('☐'));
    assert_eq!(
        new.unwrap().style.fg,
        Some(crate::design::icon_color(&theme))
    );
    for line in &lines[4..lines.len() - 1] {
        let inside = &line.spans[1..line.spans.len() - 1];
        assert!(inside
            .iter()
            .all(|span| span.style.bg == Some(card_fill(&theme))));
    }
}

#[test]
fn a_lit_open_card_lights_its_down_chevron() {
    let theme = Theme::default();
    let card = PlanCard {
        open: true,
        ..PlanCard::of(&step(FULL, ToolStatus::Success)).unwrap()
    };
    let mut row = card.lines(40, &theme, (None, false))[2].clone();
    PlanCard::light(&mut row, &theme);
    let chevron = (row.spans.iter()).find(|span| span.content.starts_with('▾'));
    assert_eq!(chevron.unwrap().style.fg, Some(theme.colors.list_primary));
}

#[test]
fn an_open_cards_todo_rows_name_their_todos() {
    let args = r#"{"name":"Plan","overview":"Many agents at once.","todos":[{"content":"Shard"},{"content":"Test"}]}"#;
    let mut card = PlanCard::of(&step(args, ToolStatus::Success)).unwrap();
    card.open = true;
    let lines = card.lines(40, &Theme::default(), (None, false));
    let row = |needle: &str| {
        (lines.iter())
            .position(|line| line.spans.iter().any(|span| span.content.contains(needle)))
            .unwrap()
    };
    assert_eq!(card.todo_at_row(&lines, row("Shard")), Some(0));
    assert_eq!(card.todo_at_row(&lines, row("Test")), Some(1));
    assert_eq!(
        card.todo_at_row(&lines, lines.len() - 1),
        None,
        "the border"
    );
    assert_eq!(card.todo_at_row(&lines, 2), None, "the title");
}
