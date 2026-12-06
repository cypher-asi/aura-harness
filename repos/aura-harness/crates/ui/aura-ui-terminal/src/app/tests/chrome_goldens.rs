//! Cell goldens of the panel chrome: whole screens with the bars, their
//! tabs and accent (at rest and mid-swipe, in each tab style), the body
//! frames with borders on and off, hosted bodies, a scrollbar, the plan
//! bar and the review bar. Recorded on the chrome drawn cell by cell,
//! before batch 4b of the zui migration (`repos/zui/docs/design.md`),
//! so the chrome drawn through zui must give the same cells.
//!
//! A blank cell's foreground colour shows nowhere, so it is left out of
//! the comparison: the old chrome styled the blank cells of a border
//! with no lines, the chrome on zui leaves them be.
//!
//! A missing golden is written; `AURA_UPDATE_GOLDENS=1` writes them all
//! again.

use super::*;
use crate::app::{ChatTab, SidePanelTab};
use crate::events::{
    AgentSummary, ChannelCommand, PlanReviewView, PlanView, QueuedItemView, TodoState, TodoView,
};
use crate::{BorderPanel, PanelBorders, TabStyle, Theme};
use ratatui::buffer::Buffer;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

const WIDTH: u16 = 140;
const HEIGHT: u16 = 44;

/// The screen `app` draws in `theme`, `width` columns wide.
fn draw(app: &mut App, theme: &Theme, width: u16) -> Buffer {
    let backend = ratatui::backend::TestBackend::new(width, HEIGHT);
    let mut terminal = ratatui::Terminal::new(backend).expect("a test terminal");
    terminal
        .draw(|frame| crate::render(frame, app, theme))
        .expect("drawn");
    terminal.backend().buffer().clone()
}

/// Every cell's symbol, row by row, then each run of cells with a look
/// other than the default's: its row, columns and look.
fn dump(buf: &Buffer) -> String {
    let area = buf.area;
    let mut out = String::new();
    for y in area.top()..area.bottom() {
        let row: String = (area.left()..area.right())
            .map(|x| buf[(x, y)].symbol())
            .collect();
        let _ = writeln!(out, "{row}");
    }
    out.push_str("--\n");
    for y in area.top()..area.bottom() {
        let mut x = area.left();
        while x < area.right() {
            let look = look(buf, x, y);
            let start = x;
            while x < area.right() && self::look(buf, x, y) == look {
                x += 1;
            }
            if look != self::look(&Buffer::empty(ratatui::layout::Rect::new(0, 0, 1, 1)), 0, 0) {
                let _ = writeln!(out, "{y} {start}..{x} {look}");
            }
        }
    }
    out
}

fn look(buf: &Buffer, x: u16, y: u16) -> String {
    let cell = &buf[(x, y)];
    format!(
        "{:?} {:?} {:?} {:?}",
        cell.fg, cell.bg, cell.modifier, cell.underline_color
    )
}

/// Compare `buf` with the chrome's golden `name`.
fn check(name: &str, buf: &Buffer) {
    check_in("chrome", name, buf);
}

/// Compare `buf` with the golden `name` of `folder`, writing it when it
/// is missing or goldens are being recorded again.
pub(super) fn check_in(folder: &str, name: &str, buf: &Buffer) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/app/tests/golden")
        .join(folder);
    let path = dir.join(format!("{name}.txt"));
    let got = dump(buf);
    let update = std::env::var_os("AURA_UPDATE_GOLDENS").is_some();
    if update || !path.exists() {
        std::fs::create_dir_all(&dir).expect("the goldens' folder");
        std::fs::write(&path, &got).expect("the golden written");
        return;
    }
    let want = shown(&std::fs::read_to_string(&path).expect("the golden read"));
    let got = shown(&got);
    if want != got {
        let first = want
            .lines()
            .zip(got.lines())
            .position(|(a, b)| a != b)
            .unwrap_or(0);
        panic!(
            "{name} differs from its golden from line {first}:\nwant: {}\n got: {}",
            want.lines().nth(first).unwrap_or_default(),
            got.lines().nth(first).unwrap_or_default()
        );
    }
}

/// `dump` with the foreground colour of its blank cells left out, each
/// cell's look on a line of its own.
fn shown(dump: &str) -> String {
    let (rows, runs) = dump.split_once("--\n").unwrap_or((dump, ""));
    let rows: Vec<Vec<char>> = rows.lines().map(|row| row.chars().collect()).collect();
    let mut out = rows
        .iter()
        .map(|row| row.iter().collect::<String>() + "\n")
        .collect::<String>();
    for run in runs.lines() {
        let mut parts = run.splitn(3, ' ');
        let (Some(y), Some(span), Some(look)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let y: usize = y.parse().unwrap_or_default();
        let (from, to) = span.split_once("..").unwrap_or_default();
        let (from, to): (usize, usize) = (from.parse().unwrap_or(0), to.parse().unwrap_or(0));
        for x in from..to {
            let blank = rows.get(y).and_then(|row| row.get(x)) == Some(&' ');
            let rest = match look.strip_prefix("Rgb(") {
                Some(rgb) => rgb.split_once(") ").map(|(_, rest)| rest),
                None => look.split_once(' ').map(|(_, rest)| rest),
            };
            let look = match rest {
                Some(rest) if blank => format!("_ {rest}"),
                _ => look.to_string(),
            };
            if look != "_ Reset NONE Reset" {
                let _ = writeln!(out, "{y} {x} {look}");
            }
        }
    }
    out
}

fn todo(content: &str, state: TodoState) -> TodoView {
    TodoView {
        id: None,
        content: content.to_string(),
        state,
        assignee: None,
        task: None,
        proof: None,
        ready: false,
    }
}

/// An agent on screen with a named plan, an open to-do list, two queued
/// messages and enough agents that their list scrolls.
fn busy_app() -> App {
    let mut app = App::new();
    let agents: Vec<AgentSummary> = (0..40)
        .map(|i| AgentSummary {
            id: format!("a{i}"),
            name: format!("Agent {i}"),
            ..AgentSummary::default()
        })
        .collect();
    app.process_command(UiCommand::SetAgents(agents));
    app.process_command(UiCommand::SetActiveAgent("a0".to_string()));
    app.process_command(UiCommand::SetPlan(Some(PlanView {
        path: ".aura/plans/auth.plan.md".to_string(),
        name: "Auth".to_string(),
        ..PlanView::default()
    })));
    app.process_command(UiCommand::SetTodos(vec![
        todo("Write the lexer", TodoState::InProgress),
        todo("Run the tests", TodoState::Pending),
    ]));
    let queued = |id, text: &str| QueuedItemView {
        id,
        text: text.to_string(),
        editable: true,
        urgent: false,
    };
    app.process_command(UiCommand::SetQueue(vec![
        queued(1, "first"),
        queued(2, "second"),
    ]));
    app
}

/// The themes and tab styles every screen is drawn in.
fn themes() -> Vec<(&'static str, Theme)> {
    let mut out = vec![("cyber", Theme::cyber()), ("day", Theme::day())];
    for (name, style) in [
        ("bottom", TabStyle::Bottom),
        ("borderless", TabStyle::Borderless),
    ] {
        out.push((name, Theme::cyber().with_tab_style(style)));
    }
    out.push((
        "borders_off",
        Theme::cyber().with_borders(PanelBorders::all(false)),
    ));
    out.push((
        "chat_borders_off",
        Theme::cyber().with_borders(PanelBorders::all(true).with(BorderPanel::Main, false)),
    ));
    out
}

#[test]
fn the_chrome_at_rest_in_every_theme_and_tab_style() {
    for (name, theme) in themes() {
        let mut app = busy_app();
        check(&format!("rest_{name}"), &draw(&mut app, &theme, WIDTH));
        let mut app = busy_app();
        check(&format!("narrow_{name}"), &draw(&mut app, &theme, 72));
    }
}

#[test]
fn the_accent_mid_swipe_in_every_tab_style() {
    for (name, theme) in themes() {
        let t0 = Instant::now();
        let mut app = busy_app();
        app.set_frame_time(Some(t0));
        draw(&mut app, &theme, WIDTH);
        app.show_chat_tab(ChatTab::Graph);
        app.show_side_tab(SidePanelTab::Repo);
        draw(&mut app, &theme, WIDTH);
        app.set_frame_time(Some(t0 + Duration::from_millis(40)));
        check(&format!("swipe_{name}"), &draw(&mut app, &theme, WIDTH));
    }
}

#[test]
fn hosted_bars_and_bodies() {
    for (name, theme) in themes() {
        let mut app = busy_app();
        app.set_host_chrome(true);
        check(&format!("hosted_{name}"), &draw(&mut app, &theme, WIDTH));
    }
}

#[test]
fn the_review_bar() {
    for (name, theme) in themes() {
        let (_dir, mut app) = app_in_channel("co");
        app.process_command(UiCommand::Channel(ChannelCommand::PlanReviews {
            channel_id: "c1".to_string(),
            reviews: vec![PlanReviewView {
                member: "re".to_string(),
                code: "RE36".to_string(),
                subject: "Login".to_string(),
                path: ".aura/plans/login.plan.md".to_string(),
                name: "Login form".to_string(),
                text: "# Login form\n".to_string(),
                revising: false,
                at_ms: 1,
            }],
        }));
        check(&format!("review_{name}"), &draw(&mut app, &theme, WIDTH));
    }
}
