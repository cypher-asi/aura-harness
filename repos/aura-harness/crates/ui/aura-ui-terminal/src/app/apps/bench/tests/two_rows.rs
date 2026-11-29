//! Each BENCH item takes two rows, and the whole of it is one row of the
//! list: the pointer finds it from either, and the wheel scrolls items
//! without moving the highlight.

use super::*;
use crate::app::HoverTarget;
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

/// The app on BENCH with `count` benchmarks, the panel focused, drawn.
fn many(count: usize) -> App {
    let (mut app, _rx) = app_with_benches();
    let benches = (0..count).map(|n| view(&n.to_string())).collect();
    app.process_command(UiCommand::BenchList { benches });
    app.show_agents_tab(AgentsTab::Bench);
    app.focus = PanelFocus::Swarm;
    draw(&mut app);
    app
}

fn draw(app: &mut App) {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 30)).unwrap();
    terminal
        .draw(|frame| crate::render(frame, app, &crate::Theme::default()))
        .unwrap();
}

fn mouse(app: &mut App, kind: MouseEventKind, (column, row): (u16, u16)) {
    app.handle_mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::empty(),
    });
}

/// The screen cell of the first and the second row of item `index`.
fn rows_of(app: &App, index: usize) -> [(u16, u16); 2] {
    let area = app.bench.rows_area.expect("the list is drawn");
    let offset = index - app.bench_list_scroll();
    let y = area.y + u16::try_from(offset * crate::app::BENCH_ROWS).unwrap();
    [(area.x + 10, y), (area.x + 10, y + 1)]
}

#[test]
fn the_pointer_lights_and_picks_an_item_from_either_of_its_rows() {
    let mut app = many(4);
    for at in rows_of(&app, 2) {
        mouse(&mut app, MouseEventKind::Moved, at);
        assert_eq!(app.hover(), Some(HoverTarget::BenchRow(2)), "{at:?}");
    }
    let [_, second] = rows_of(&app, 1);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), second);
    assert_eq!(
        app.selected_bench(),
        1,
        "a click on its detail row picks it"
    );
}

#[test]
fn keys_move_an_item_at_a_time_and_the_wheel_never_moves_the_highlight() {
    let mut app = many(30);
    assert_eq!(app.selected_bench(), 0);
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.selected_bench(), 1, "one item, not one row");

    let [at, _] = rows_of(&app, 1);
    for _ in 0..4 {
        mouse(&mut app, MouseEventKind::ScrollDown, at);
    }
    draw(&mut app);
    assert_eq!(app.selected_bench(), 1, "the wheel leaves the highlight");
    assert!(app.bench_list_scroll() > 1, "and scrolls the items");

    // The highlight stays in view as it moves: only the items that fit
    // on two rows each count.
    app.handle_key(key(KeyCode::Home));
    for _ in 0..20 {
        app.handle_key(key(KeyCode::Down));
    }
    draw(&mut app);
    let area = app.bench.rows_area.unwrap();
    let fit = usize::from(area.height) / crate::app::BENCH_ROWS;
    let (first, lit) = (app.bench_list_scroll(), app.selected_bench());
    assert!(first <= lit && lit < first + fit, "{first} {lit} {fit}");
}
