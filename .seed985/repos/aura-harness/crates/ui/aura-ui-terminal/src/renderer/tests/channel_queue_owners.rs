//! QUEUE names each entry's agent by its code, as MEMBERS and the chat
//! do (`RUS515`, never `rust-engineer #515`), on its row, in its detail
//! and in its menu: a listed agent's own code, an archived member's, and
//! for an agent the app doesn't know, the code its label or branch gives
//! (`engineer #30` is `ENG30` by the roster's abbreviation). An owner
//! nothing resolves shows its label, never a blank.

use super::channel_queue::{
    entry, open_entry, queue_app_with_events, row_text, send_queue, zode_queue,
};
use super::*;
use crate::events::{
    AgentDefinitionSummary, AgentSummary, MergeEntryView, MergeQueueView, MergeStateView,
    UiCommand, UiEvent,
};
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;

/// `#zode`'s queue, each entry pushed by an agent known another way:
/// - `lexer` by the listed `rust-engineer #36` (`RUS36`), by its name;
/// - `escapes` by `rust-engineer #515`, an archived member (`RUS515`);
/// - `readme` by `engineer #30`, whom the app doesn't know;
/// - `flaky-rus77` by `rust-engineer #77`, whom it doesn't know either;
/// - `hero` by `designer #8`, a definition the roster has no
///   abbreviation for, on a branch without a code.
fn owners_queue() -> MergeQueueView {
    let mut queue = zode_queue();
    let labels = ["rust-engineer #36", "rust-engineer #515", "engineer #30"];
    for (entry, label) in queue.entries.iter_mut().zip(labels) {
        entry.agent = Some(label.to_string());
    }
    let pushed = |id: &str, branch: &str, label: &str| MergeEntryView {
        agent: Some(label.to_string()),
        ..entry(id, branch, MergeStateView::Queued)
    };
    queue.entries.extend([
        pushed("q4", "aura/flaky-rus77", "rust-engineer #77"),
        pushed("q5", "work/hero", "designer #8"),
    ]);
    queue
}

fn agent(id: &str, name: &str, code: &str, definition: &str) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        name: name.to_string(),
        code: Some(code.to_string()),
        definition: Some(definition.to_string()),
        ..AgentSummary::default()
    }
}

fn definition(name: &str, abbreviation: &str) -> AgentDefinitionSummary {
    AgentDefinitionSummary {
        name: name.to_string(),
        description: String::new(),
        abbreviation: Some(abbreviation.to_string()),
        programmed: None,
    }
}

/// QUEUE with [`owners_queue`]: `RUS36` listed, `RUS515` archived from
/// `#zode`, and the roster abbreviating `rust-engineer` as `RUS` and
/// `engineer` as `ENG`.
fn owners_app() -> (crate::App, tokio::sync::mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = queue_app_with_events();
    let mut channels = app.channels().to_vec();
    channels[0].archived_members = vec![agent(
        "old",
        "rust-engineer #515",
        "RUS515",
        "rust-engineer",
    )];
    app.process_command(UiCommand::SetChannels(channels));
    app.process_command(UiCommand::SetAgents(vec![AgentSummary {
        running: true,
        ..agent("r36", "rust-engineer #36", "RUS36", "rust-engineer")
    }]));
    app.process_command(UiCommand::SetAgentDefinitions(vec![
        definition("rust-engineer", "RUS"),
        definition("engineer", "ENG"),
    ]));
    send_queue(&mut app, owners_queue());
    (app, rx)
}

fn draw(app: &mut crate::App) -> Buffer {
    super::channel_queue::queue_buffer(app, &test_theme())
}

/// The first row of the entry titled `title`.
fn title_row(buffer: &Buffer, title: &str) -> String {
    row_text(buffer, row_of(buffer, title))
}

/// The detail's `Agent` fact of the entry titled `title`.
fn agent_fact(app: &mut crate::App, title: &str) -> String {
    open_entry(app, title);
    let detail = draw(app);
    (0..detail.area.height)
        .map(|y| row_text(&detail, y))
        .find(|text| text.contains("Agent"))
        .unwrap_or_default()
}

#[test]
fn every_owner_reads_as_its_code_on_its_row() {
    let (mut app, _rx) = owners_app();
    let buffer = draw(&mut app);
    for (title, code, name) in [
        ("lexer", "RUS36", "rust-engineer"),
        ("escapes", "RUS515", "rust-engineer"),
        ("readme", "ENG30", "engineer #30"),
        ("flaky-rus77", "RUS77", "rust-engineer"),
    ] {
        let row = title_row(&buffer, title);
        assert!(row.contains(code), "{title} shows {code}: {row}");
        assert!(!row.contains(name), "{title} shows no name: {row}");
    }
    let hero = title_row(&buffer, "hero");
    assert!(hero.contains("designer #8"), "never a blank: {hero}");
}

#[test]
fn a_listed_members_code_links_to_it_in_the_row_and_the_detail() {
    let (mut app, mut rx) = owners_app();
    let buffer = draw(&mut app);
    let y = row_of(&buffer, "lexer");
    let (x, _) = find_cell(&buffer, y, "RUS36").expect("the code");
    mouse_at(&mut app, MouseEventKind::Moved, (x, y));
    assert!(app.hovers_link(), "a hand over the code");

    let fact = agent_fact(&mut app, "lexer");
    assert!(
        fact.contains("RUS36") && !fact.contains("rust-engineer"),
        "{fact}"
    );
    let detail = draw(&mut app);
    let y = (0..detail.area.height)
        .find(|&y| row_text(&detail, y).contains("Agent"))
        .unwrap();
    let (x, _) = find_cell(&detail, y, "RUS36").unwrap();
    super::channel_queue::sent(&mut rx);
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), (x, y));
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), (x, y));
    let events = super::channel_queue::sent(&mut rx);
    assert!(
        events.iter().any(|event| matches!(
            event,
            UiEvent::SelectAgent(id) | UiEvent::FocusAgent(id) if id == "r36"
        )),
        "{events:?}"
    );
}

#[test]
fn an_archived_members_code_is_shown_plain_in_the_row_and_the_detail() {
    let (mut app, _rx) = owners_app();
    let buffer = draw(&mut app);
    let y = row_of(&buffer, "escapes");
    let (x, _) = find_cell(&buffer, y, "RUS515").expect("the code");
    mouse_at(&mut app, MouseEventKind::Moved, (x, y));
    assert!(!app.hovers_link(), "no agent to open");

    let fact = agent_fact(&mut app, "escapes");
    assert!(fact.contains("RUS515"), "{fact}");
    assert!(!fact.contains("rust-engineer"), "{fact}");
}

#[test]
fn unknown_agents_of_different_kinds_read_as_their_definitions_codes() {
    let (mut app, _rx) = owners_app();
    let fact = agent_fact(&mut app, "readme");
    assert!(
        fact.contains("ENG30") && !fact.contains("engineer #30"),
        "{fact}"
    );
    let (mut app, _rx) = owners_app();
    let fact = agent_fact(&mut app, "flaky-rus77");
    assert!(
        fact.contains("RUS77") && !fact.contains("rust-engineer"),
        "{fact}"
    );
}

#[test]
fn an_owner_nothing_resolves_keeps_its_label_in_the_detail() {
    let (mut app, _rx) = owners_app();
    let fact = agent_fact(&mut app, "hero");
    assert!(fact.contains("designer #8"), "{fact}");
}
