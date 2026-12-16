use super::*;
use crate::events::UiCommand;
use crate::themes::Theme;
use aura_core_types::memory::{MemoryAuthor, MemoryChange};
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::backend::TestBackend;

const AGENT: &str = "aa";

/// An hour ago, in Unix milliseconds: rows read `1h ago`.
fn an_hour_ago() -> u64 {
    aura_core_types::time::now_ms() - 3_600_000
}

fn tx(seq: u64, change: MemoryChange, by: MemoryAuthor) -> (u64, MemoryPayload) {
    (seq, MemoryPayload::new(change, by, None, an_hour_ago()))
}

fn add(id: MemoryId, text: &str) -> MemoryChange {
    MemoryChange::Add {
        id,
        text: text.into(),
        tags: vec![],
    }
}

/// An app on the MEMORY tab of agent [`AGENT`], sent `txs`.
fn app_with(txs: Vec<(u64, MemoryPayload)>) -> App {
    let mut app = App::new();
    app.process_command(UiCommand::Memories(crate::events::MemoryLog {
        agent_id: AGENT.into(),
        txs,
        all: true,
    }));
    app.show_records_tab(crate::app::RecordsTab::Memory);
    app
}

fn screen(app: &mut App) -> String {
    let mut terminal = ratatui::Terminal::new(TestBackend::new(300, 40)).unwrap();
    terminal
        .draw(|frame| crate::render(frame, app, &Theme::cyber()))
        .unwrap();
    let buffer = terminal.backend().buffer().clone();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn click(app: &mut App, (column, row): (u16, u16)) {
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    });
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Up(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    });
}

#[test]
fn the_tab_lists_the_memories_newest_changed_first_with_who_and_how() {
    let (a, b) = (MemoryId::generate(), MemoryId::generate());
    let agent = MemoryAuthor::Agent {
        agent: aura_core_types::AgentId::new([1; 32]),
    };
    let mut app = app_with(vec![
        tx(1, add(a, "The API runs on port 8080"), agent),
        tx(2, add(b, "Releases are cut on Fridays"), MemoryAuthor::User),
        tx(
            3,
            MemoryChange::Edit {
                id: a,
                text: Some("The API runs on port 9090".into()),
                tags: Some(vec!["api".into()]),
            },
            agent,
        ),
    ]);
    let texts: Vec<&str> = app.memories().iter().map(|m| m.text.as_str()).collect();
    assert_eq!(
        texts,
        ["The API runs on port 9090", "Releases are cut on Fridays"]
    );
    let shown = screen(&mut app);
    for needle in [
        "MEMORY",
        "port 9090",
        "agent · edited · api",
        "user · added",
    ] {
        assert!(shown.contains(needle), "{needle} in\n{shown}");
    }
}

#[test]
fn a_click_opens_a_memory_with_each_transaction_about_it_and_back_goes_back() {
    let (a, other) = (MemoryId::generate(), MemoryId::generate());
    let mut app = app_with(vec![
        tx(4, add(a, "first"), MemoryAuthor::User),
        tx(5, add(other, "unrelated"), MemoryAuthor::User),
        tx(
            7,
            MemoryChange::Edit {
                id: a,
                text: Some("second".into()),
                tags: None,
            },
            MemoryAuthor::Extraction,
        ),
    ]);
    assert_eq!(
        app.memories()[app.selected_memory()].text,
        "second",
        "newest changed"
    );
    screen(&mut app);
    let rows = app.memory.rows_area.expect("drawn");
    click(&mut app, (rows.x + 2, rows.y));
    let (_, _, history) = app.open_memory().expect("open");
    assert_eq!(
        history.iter().map(|(seq, _)| *seq).collect::<Vec<_>>(),
        [4, 7]
    );
    // It is removed while open: the history gains the removal.
    app.process_command(UiCommand::Memories(crate::events::MemoryLog {
        agent_id: AGENT.into(),
        txs: vec![(
            9,
            MemoryPayload::new(MemoryChange::Remove { id: a }, MemoryAuthor::User, None, 9),
        )],
        all: false,
    }));
    let shown = screen(&mut app);
    for needle in [
        "#4 added · user",
        "#7 edited · extracted",
        "#9 removed · user",
        "Removed.",
    ] {
        assert!(shown.contains(needle), "{needle} in\n{shown}");
    }
    assert!(!shown.contains("unrelated"));
    let back = app.memory.back_area.expect("the back row is drawn");
    click(&mut app, (back.x + 1, back.y));
    assert!(app.open_memory().is_none());
    assert_eq!(app.memories().len(), 1);
}

#[test]
fn the_wheel_scrolls_the_list_without_moving_the_selection() {
    let txs = (1..=40)
        .map(|n| {
            tx(
                n,
                add(MemoryId::generate(), &format!("memory {n}")),
                MemoryAuthor::User,
            )
        })
        .collect();
    let mut app = app_with(txs);
    screen(&mut app);
    let rows = app.memory.rows_area.expect("drawn");
    let selected = app.selected_memory();
    for _ in 0..5 {
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: rows.x + 2,
            row: rows.y + 1,
            modifiers: KeyModifiers::NONE,
        });
    }
    screen(&mut app);
    assert!(app.memory.scroll > 0, "the list scrolled");
    assert_eq!(
        app.selected_memory(),
        selected,
        "the wheel doesn't move the highlight"
    );
    click(&mut app, (rows.x + 2, rows.y));
    assert!(
        app.open_memory().is_some(),
        "a click opens the row under it"
    );
}

#[test]
fn a_cloud_agents_memories_and_another_agents_tx_are_kept_apart() {
    let id = MemoryId::generate();
    let cloud = MemoryAuthor::Agent {
        agent: aura_core_types::AgentId::new([9; 32]),
    };
    // The txs of a cloud agent, copied back with its record.
    let mut app = app_with(vec![tx(12, add(id, "made on the machine"), cloud)]);
    app.process_command(UiCommand::Memories(crate::events::MemoryLog {
        agent_id: "bb".into(),
        txs: vec![(
            1,
            MemoryPayload::new(add(MemoryId::generate(), "someone else"), cloud, None, 1),
        )],
        all: false,
    }));
    app.process_command(UiCommand::Memories(crate::events::MemoryLog {
        agent_id: AGENT.into(),
        txs: vec![(
            12,
            MemoryPayload::new(add(id, "made on the machine"), cloud, None, 1),
        )],
        all: false,
    }));
    let texts: Vec<&str> = app.memories().iter().map(|m| m.text.as_str()).collect();
    assert_eq!(
        texts,
        ["made on the machine"],
        "no duplicate, nothing of another agent"
    );
    assert!(screen(&mut app).contains("made on the machine"));
}

#[test]
fn an_agent_without_memories_says_how_it_gets_them() {
    let mut app = app_with(Vec::new());
    assert!(screen(&mut app).contains("No memories yet"));
}
