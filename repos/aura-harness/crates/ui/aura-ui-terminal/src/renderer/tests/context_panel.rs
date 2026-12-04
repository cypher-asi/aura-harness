//! The context ring at the right end of the footer, the card the pointer
//! on it opens and the CONTEXT panel a click opens.

use super::*;
use crate::events::{CallStats, ContextView, UiCommand};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};

/// An agent whose last call counted 50k of a 200k window, its parts as
/// the loop measured them.
fn app_with_context() -> crate::App {
    with_context(crate::App::new())
}

/// `app` once its agent's last call counted 50k of a 200k window.
fn with_context(mut app: crate::App) -> crate::App {
    app.process_command(UiCommand::CallStats(CallStats {
        model: "aura-claude-sonnet-4-6".to_string(),
        input_tokens: 10_000,
        cache_read_tokens: 40_000,
        output_tokens: 900,
        context_limit: Some(200_000),
        ..CallStats::default()
    }));
    app.process_command(UiCommand::SetContext(ContextView {
        system_tokens: 3_000,
        tools_tokens: 8_000,
        mcp_tokens: 1_000,
        subagents_tokens: 500,
        skills_tokens: 0,
        memory_tokens: 0,
        conversation_tokens: 30_000,
        total_tokens: 42_500,
        limit_tokens: Some(200_000),
    }));
    app
}

/// The rows of the screen with `needle`, joined, for messages.
fn rows_with<'a>(rows: &'a [String], needle: &str) -> Vec<&'a String> {
    rows.iter().filter(|row| row.contains(needle)).collect()
}

#[test]
fn test_the_ring_ends_the_footer_past_the_placement_switch() {
    let mut app = app_with_context();
    let rows = render_rows(&mut app, 170);
    let footer = rows.len() - 1;
    assert!(
        rows[..footer].iter().all(|row| !row.contains('◔')),
        "the chat and the input leave it out:\n{}",
        rows.join("\n")
    );

    let ring = app.context_ring_area().expect("the ring's area");
    assert_eq!(usize::from(ring.y), footer, "on the footer");
    assert_eq!((ring.width, ring.height), (5, 1));
    let chars: Vec<char> = rows[footer].chars().collect();
    assert_eq!(
        columns(&chars, usize::from(ring.x), usize::from(ring.right())),
        "◔ 25%"
    );
    assert!(
        rows[footer].contains("● Ready  💻  local  ◔ 25%"),
        "two columns past the switch: {:?}",
        rows[footer]
    );
}

#[test]
fn test_the_ring_stays_in_the_footer_on_every_chat_tab() {
    use crate::app::ChatTab;

    let mut app = app_with_context();
    render_rows(&mut app, 170);
    let ring = app.context_ring_area().expect("the ring on the chat");
    for tab in [ChatTab::Terminal, ChatTab::Graph] {
        app.select_pane_tab(crate::PaneTab::Chat(tab));
        assert_eq!(app.chat_tab(), tab);
        let rows = render_rows(&mut app, 170);
        assert_eq!(app.context_ring_area(), Some(ring), "{tab:?}");
        assert!(rows[rows.len() - 1].contains("◔ 25%"), "{tab:?}");
    }
}

#[test]
fn test_the_pointer_on_the_ring_opens_a_card_of_what_fills_the_context() {
    let mut app = app_with_context();
    render_rows(&mut app, 170);
    let ring = app.context_ring_area().expect("the ring's area");
    mouse_at(&mut app, MouseEventKind::Moved, (ring.x + 2, ring.y));
    let rows = render_rows(&mut app, 170);
    let screen = rows.join("\n");

    let top = line_with(&rows, "┌ CONTEXT ");
    let bottom = line_with(&rows, "click for details ┘");
    assert_eq!(
        bottom + 1,
        usize::from(ring.y),
        "the card stands on the row above the ring:\n{screen}"
    );
    assert!(
        rows[top + 1].contains("25% full") && rows[top + 1].contains("50.0k / 200k tokens"),
        "{screen}"
    );
    assert!(rows[top + 2].contains('█'), "the bar:\n{screen}");
    let parts = [
        ("█", "System prompt", "3.0k"),
        ("█", "Tools", "8.0k"),
        ("▓", "MCP tools", "1.0k"),
        ("▓", "Subagents", "500"),
        ("█", "Messages", "37.5k"),
    ];
    assert_eq!(bottom - top - 3, parts.len(), "a row a part:\n{screen}");
    for (row, (glyph, part, tokens)) in rows[top + 3..bottom].iter().zip(parts) {
        assert!(
            row.contains(&format!("{glyph} {part}")) && row.contains(&format!("{tokens} │")),
            "{part}: {row:?}"
        );
    }
    assert!(
        !screen.contains("Free space"),
        "the bar shows it:\n{screen}"
    );
    let right = usize::from(ring.right()) - 1;
    assert_eq!(
        (
            rows[top].chars().nth(right),
            rows[bottom].chars().nth(right)
        ),
        (Some('┐'), Some('┘')),
        "right-aligned with the ring:\n{screen}"
    );

    // It goes with the pointer, past the column either side of the ring.
    mouse_at(&mut app, MouseEventKind::Moved, (ring.x - 2, ring.y));
    let screen = render_rows(&mut app, 170).join("\n");
    assert!(!screen.contains("click for details"), "{screen}");
}

#[test]
fn test_while_busy_the_stop_button_does_not_share_its_row_with_the_ring() {
    let mut app = with_context(app_with_model(None));
    submit_message(&mut app, "hi");
    assert!(app.is_busy());
    let rows = render_rows(&mut app, 170);
    let y = rows.len() - INPUT_FROM_BOTTOM;
    assert!(rows[y].contains(" ■  │"), "{:?}", rows[y]);
    assert!(!rows[y].contains('◔'), "{:?}", rows[y]);
    let ring = app.context_ring_area().expect("the ring in the footer");
    assert_eq!(usize::from(ring.y), rows.len() - 1);
}

#[test]
fn test_the_ring_is_never_drawn_in_the_input_box() {
    let mut app = with_context(app_with_model(None));
    submit_message(&mut app, "hi");
    for width in 20..=100 {
        let rows = render_rows(&mut app, width);
        if rows.len() <= INPUT_FROM_BOTTOM {
            continue;
        }
        let input = &rows[rows.len() - INPUT_FROM_BOTTOM];
        assert!(!input.contains('◔'), "{width}: {input:?}");
    }
}

#[test]
fn test_a_front_end_that_draws_rings_gets_a_blank_anchor_and_the_share() {
    let mut app = app_with_context();
    app.set_host_rings(true);
    let buffer = render_buffer(&mut app, 170);
    let ring = app.context_ring_area().expect("the ring's area");
    let cells: String = (ring.x..ring.right())
        .map(|x| buffer[(x, ring.y)].symbol())
        .collect();
    assert_eq!(cells, " ".repeat(usize::from(ring.width)));
    let shown = app.context_indicator().expect("the snapshot");
    assert_eq!(shown.percent, Some(25));
    assert_eq!(shown.share, "25%");
    assert!(
        shown.summary_left.contains("25% full"),
        "{:?}",
        shown.summary_left
    );
    assert!(!shown.hovered);

    mouse_at(&mut app, MouseEventKind::Moved, (ring.x, ring.y));
    let screen = render_rows(&mut app, 170).join("\n");
    assert!(
        !screen.contains("click for details"),
        "the front end draws the card: {screen}"
    );
    assert!(app.context_indicator().expect("the snapshot").hovered);
}

#[test]
fn test_clicking_the_ring_opens_the_panel_with_every_part() {
    let mut app = app_with_context();
    render_rows(&mut app, 170);
    let ring = app.context_ring_area().expect("the ring's area");
    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (ring.x, ring.y),
    );
    assert_eq!(app.dialog(), Some(crate::app::Dialog::Context));

    let rows = render_rows(&mut app, 170);
    let screen = rows.join("\n");
    assert!(screen.contains("CONTEXT"), "{screen}");
    assert!(screen.contains("◔ 25% of 200k"), "the meta line: {screen}");
    assert!(
        screen.contains("50.0k of 200k tokens, as the model counted them"),
        "{screen}"
    );
    for (part, tokens, share) in [
        ("System prompt", "3.0k", "1.5%"),
        ("Tools", "8.0k", "4.0%"),
        ("MCP tools", "1.0k", "0.5%"),
        ("Subagents", "500", "0.2%"),
        // The rest of the model's count: 50k less the parts above.
        ("Messages", "37.5k", "18.7%"),
        ("Free space", "150k", "75.0%"),
    ] {
        let row = rows_with(&rows, part);
        let row = row
            .first()
            .unwrap_or_else(|| panic!("no {part}:\n{screen}"));
        assert!(
            row.contains(tokens) && row.contains(share),
            "{part}: {row:?}"
        );
    }
    assert!(
        !screen.contains("Skills"),
        "a part with nothing is left out"
    );

    // Esc closes it.
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::empty()));
    assert_eq!(app.dialog(), None);
}

#[test]
fn test_the_panels_bar_is_coloured_by_part_and_free_space_is_faint() {
    let mut app = app_with_context();
    run_slash(&mut app, "/context");
    let buffer = render_buffer(&mut app, 170);
    let theme = test_theme();
    // The bar: the row of block cells under USED.
    let bar_row = (0..buffer.area.height)
        .find(|&y| {
            (0..buffer.area.width).any(|x| buffer[(x, y)].symbol() == "█")
                && (0..buffer.area.width).any(|x| buffer[(x, y)].symbol() == "░")
        })
        .expect("the bar");
    let cells: Vec<_> = (0..buffer.area.width)
        .map(|x| &buffer[(x, bar_row)])
        .filter(|cell| matches!(cell.symbol(), "█" | "░"))
        .collect();
    let free = cells.iter().filter(|c| c.symbol() == "░").count();
    let messages = cells
        .iter()
        .filter(|c| c.fg == theme.colors.success)
        .count();
    assert!(
        free * 100 / cells.len() >= 70,
        "free is three quarters: {free}/{}",
        cells.len()
    );
    assert!(messages > 0, "messages have their colour");
    assert!(cells
        .iter()
        .filter(|c| c.symbol() == "░")
        .all(|c| c.fg == theme.colors.faint));
}

#[test]
fn test_before_any_call_the_panel_says_nothing_filled_it_yet() {
    let mut app = crate::App::new();
    run_slash(&mut app, "/context");
    let screen = render_rows(&mut app, 140).join("\n");
    assert!(screen.contains("CONTEXT"), "{screen}");
    assert!(screen.contains("Nothing yet"), "{screen}");
    assert_eq!(app.context_ring_area(), None, "no ring without a count");
}
