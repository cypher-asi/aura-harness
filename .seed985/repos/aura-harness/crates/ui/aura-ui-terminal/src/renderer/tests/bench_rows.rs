//! BENCH's items, two rows each like a channel's MEMBERS: the status dot
//! in the icon column, the name and the number at the right, then a muted
//! detail under the name, every row cut with `…`.

use super::*;
use crate::components::StatusDot;
use crate::events::{BenchArm, BenchLiveRun, BenchRun, BenchStatus, BenchView, UiCommand};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;

/// `Compare #n` about `title`, Gate against Opus, in `status`.
fn bench(n: u32, title: &str, status: BenchStatus) -> BenchView {
    let arm = |label: &str| BenchArm {
        label: label.to_string(),
        runs: 2,
        finished: 1,
        ..BenchArm::default()
    };
    BenchView {
        id: format!("b{n}"),
        name: format!("Compare #{n}"),
        title: title.to_string(),
        source: "prompt".to_string(),
        status,
        arms: [arm("gate"), arm("claude/claude-opus-5-5")],
        ..BenchView::default()
    }
}

/// BENCH listing `benches`, newest first.
fn bench_app(benches: Vec<BenchView>) -> crate::App {
    let mut app = crate::App::new();
    app.process_command(UiCommand::BenchList { benches });
    app.handle_key(KeyEvent::new(KeyCode::Char('4'), KeyModifiers::ALT));
    app
}

/// One benchmark in each state, each about a title that names it.
fn every_state() -> Vec<BenchView> {
    let failed = BenchRun {
        check_passed: Some(false),
        ..BenchRun::default()
    };
    vec![
        bench(5, "queued", BenchStatus::Running),
        BenchView {
            live: vec![BenchLiveRun::default()],
            ..bench(4, "busy", BenchStatus::Running)
        },
        BenchView {
            runs: vec![BenchRun::default()],
            ..bench(3, "passed", BenchStatus::Done)
        },
        BenchView {
            runs: vec![failed],
            ..bench(2, "failed", BenchStatus::Done)
        },
        bench(1, "stopped", BenchStatus::Cancelled),
    ]
}

/// Columns of the agents panel, its borders included: up to the first
/// panel's top right corner.
fn panel_width(buffer: &Buffer) -> u16 {
    (0..buffer.area.height)
        .find_map(|y| (0..buffer.area.width).find(|&x| buffer[(x, y)].symbol() == "┐"))
        .map_or(buffer.area.width, |x| x + 1)
}

/// The agents panel's rows of `buffer`.
fn panel_rows(buffer: &Buffer) -> Vec<String> {
    let width = panel_width(buffer);
    (0..buffer.area.height)
        .map(|y| (0..width).map(|x| buffer[(x, y)].symbol()).collect())
        .collect()
}

/// Where `text` starts in the agents panel.
fn panel_cell(buffer: &Buffer, text: &str) -> (u16, u16) {
    let rows = panel_rows(buffer);
    let y = line_with(&rows, text);
    let x = char_column(&rows[y], text);
    (u16::try_from(x).unwrap(), u16::try_from(y).unwrap())
}

#[test]
fn a_benchmark_takes_two_rows_laid_out_like_members() {
    let mut app = bench_app(every_state());
    let buffer = render_buffer(&mut app, 140);
    let rows = panel_rows(&buffer);
    let at = line_with(&rows, "passed");
    let (name, detail) = (&rows[at], &rows[at + 1]);
    assert!(detail.contains("gate vs opus-5-5 · 2/4"), "{detail:?}");
    assert_eq!(
        char_column(name, "passed"),
        char_column(detail, "gate"),
        "the detail starts under the name"
    );
    let inside = name.trim_end().trim_end_matches('│').trim_end();
    assert!(inside.ends_with("#3"), "the number at the right: {name:?}");
    let next = &rows[at + 2];
    assert!(
        ['●', '◐', '○'].iter().any(|dot| next.contains(*dot)),
        "the next item's name right under: {next:?}"
    );

    let theme = test_theme();
    let y = u16::try_from(at).unwrap();
    let (_, text) = find_cell(&buffer, y, "passed").unwrap();
    assert_eq!(text.fg, Some(theme.colors.list_primary));
    let (_, gray) = find_cell(&buffer, y + 1, "gate vs").unwrap();
    assert_eq!(gray.fg, Some(theme.colors.list_secondary));
    for y in y..y + 2 {
        for x in 0..panel_width(&buffer) {
            assert!(
                !buffer[(x, y)].modifier.contains(Modifier::BOLD),
                "bold at {x},{y}"
            );
        }
    }
}

#[test]
fn each_state_has_its_dot() {
    let mut app = bench_app(every_state());
    let buffer = render_buffer(&mut app, 140);
    let theme = test_theme();
    // The item the chat shows is lit, its dot on the selection's color.
    let mut lit = 0;
    for (title, dot) in [
        ("queued", StatusDot::Waiting),
        ("busy", StatusDot::Busy),
        ("passed", StatusDot::Ok),
        ("failed", StatusDot::Failed),
        ("stopped", StatusDot::Off),
    ] {
        let (x, y) = panel_cell(&buffer, title);
        let cell = &buffer[(x - 3, y)];
        assert_eq!(cell.symbol(), dot.glyph(), "{title}");
        if cell.bg == theme.colors.selection {
            lit += 1;
            continue;
        }
        assert_eq!(cell.fg, dot.color(&theme), "{title}");
    }
    assert!(lit <= 1, "one item lit at most");
}

#[test]
fn a_long_name_and_detail_are_cut_to_the_panel() {
    let mut long = bench(
        9,
        "teach the parser every escape the spec names",
        BenchStatus::Done,
    );
    long.arms[0].label = "gate:a-very-long-routing-label-for-arm-a".to_string();
    let mut app = bench_app(vec![long]);
    let rows = panel_rows(&render_buffer(&mut app, 140));
    let at = line_with(&rows, "teach the");
    for row in [&rows[at], &rows[at + 1]] {
        let inside = row.trim_end().trim_end_matches('│');
        assert!(inside.contains('…'), "{row:?}");
    }
    assert!(
        rows[at].contains("#9"),
        "the number keeps its place: {:?}",
        rows[at]
    );
}
