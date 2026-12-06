//! The search row of every agents-panel tab: what it keeps, the keys and
//! the pointer on it, and its `+`.

use super::*;
use crate::app::{AgentsTab, AppState, BenchMode, Dialog, ModalKind};
use crate::events::{
    AgentDefinitionSummary, AgentSummary, BenchView, ChannelSummary, IntegrationView, UiCommand,
    UiEvent, VaultEntryView, VaultView, WorkflowView,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use tokio::sync::mpsc;

mod cursor;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::empty())
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
}

/// The screen as text, 160 by 40.
fn draw(app: &mut App) -> String {
    let backend = ratatui::backend::TestBackend::new(160, 40);
    let mut terminal = ratatui::Terminal::new(backend).expect("backend");
    terminal
        .draw(|frame| crate::render(frame, app, &crate::Theme::default()))
        .expect("draw");
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn press(app: &mut App, (column, row): (u16, u16)) {
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        app.handle_mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::empty(),
        });
    }
}

/// A cell of the shown tab's search row, on its text, after drawing.
fn search_cell(app: &mut App) -> (u16, u16) {
    draw(app);
    let area = app.areas.list_search.expect("a search row");
    (area.x + 6, area.y)
}

/// The search row's `+`, after drawing.
fn plus_cell(app: &mut App) -> (u16, u16) {
    draw(app);
    let (x, y) = app.list_search_add_cell().expect("the search row's +");
    (x + 1, y)
}

fn agent(id: &str, name: &str, project: &str) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        name: name.to_string(),
        project: Some(project.to_string()),
        project_id: Some(project.to_lowercase()),
        ..AgentSummary::default()
    }
}

/// Something in every searchable list.
fn stocked() -> (App, mpsc::Receiver<UiEvent>) {
    let (tx, rx) = mpsc::channel(64);
    let mut app = App::new().with_event_sender(tx);
    let channel = |id: &str, slug: &str| ChannelSummary {
        id: id.to_string(),
        slug: slug.to_string(),
        ..ChannelSummary::default()
    };
    app.process_command(UiCommand::SetChannels(vec![
        channel("c1", "zode"),
        channel("c2", "docs"),
        channel("c3", "Zebra"),
    ]));
    app.process_command(UiCommand::SetAgents(vec![
        agent("aa", "Planner", "Website"),
        agent("bb", "Reviewer", "Website"),
        agent("cc", "Drafter", "Research"),
    ]));
    let definition = |name: &str| AgentDefinitionSummary {
        name: name.to_string(),
        ..AgentDefinitionSummary::default()
    };
    app.process_command(UiCommand::SetAgentDefinitions(vec![
        definition("explorer"),
        definition("reviewer"),
    ]));
    let workflow = |id: &str, name: &str| WorkflowView {
        id: id.to_string(),
        name: name.to_string(),
        ..WorkflowView::default()
    };
    app.workflows.rows = vec![workflow("w1", "nightly"), workflow("w2", "Deploy")];
    stock_the_rest(&mut app);
    (app, rx)
}

/// [`stocked`]'s benchmarks, integrations and archived agents.
fn stock_the_rest(app: &mut App) {
    let bench = |id: &str, name: &str, title: &str| BenchView {
        id: id.to_string(),
        name: name.to_string(),
        title: title.to_string(),
        ..BenchView::default()
    };
    app.process_command(UiCommand::BenchList {
        benches: vec![
            bench("b1", "Compare #1", "fix the parser"),
            bench("b2", "Compare #2", "write docs"),
        ],
    });
    let integration = |id: &str, name: &str| IntegrationView {
        id: id.to_string(),
        name: name.to_string(),
        ..IntegrationView::default()
    };
    app.process_command(UiCommand::SetIntegrations(vec![
        integration("gh", "GitHub"),
        integration("rp", "Runpod"),
    ]));
    app.process_command(UiCommand::SetArchivedAgents(vec![
        agent("dd", "Old planner", "Website"),
        agent("ee", "Scout", "Website"),
    ]));
}

fn channel_slugs(app: &App) -> Vec<String> {
    let rows = app.channel_rows().to_vec();
    rows.iter()
        .filter_map(|row| match row {
            crate::app::ChannelRow::Channel(at) => app.channels().get(*at),
            crate::app::ChannelRow::Group(_) | crate::app::ChannelRow::Setup(_) => None,
        })
        .map(|channel| channel.slug.clone())
        .collect()
}

fn agent_names(app: &App) -> Vec<String> {
    app.project_rows()
        .iter()
        .filter_map(|row| match row {
            crate::app::ProjectListRow::Agent { index } => Some(app.agents()[*index].name.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_needle_is_the_trimmed_query_in_lower_case_and_matches_ignoring_case() {
    let search = |text: &str| ListSearch {
        text: text.to_string(),
        caret: 0,
        selection: None,
    };
    assert_eq!(search("  ZoDe ").needle().as_deref(), Some("zode"));
    assert_eq!(search("   ").needle(), None, "blanks are no query");
    assert!(name_matches("zo", "Zode"));
    assert!(!name_matches("zx", "Zode"));
    let names = ["zode", "docs", "Zebra"];
    assert_eq!(shown_indices(&names, Some("z"), |n| n), [0, 2]);
    assert_eq!(shown_indices(&names, None, |n| n), [0, 1, 2], "all");
    assert_eq!(shown_position(&[0, 2], 2, 3), 1);
    assert_eq!(shown_position(&[0, 2], 1, 3), 0, "hidden: the top");
    assert_eq!(shown_position(&[0, 2], 3, 3), 2, "the new row");
}

#[test]
fn every_tab_keeps_what_holds_its_query_ignoring_case() {
    let (mut app, _rx) = stocked();
    app.set_list_search(SearchList::Channels, "Z");
    assert_eq!(channel_slugs(&app), ["zode", "Zebra"]);

    app.set_list_search(SearchList::Projects, "review");
    assert_eq!(agent_names(&app), ["Reviewer"], "a matching agent");
    app.set_list_search(SearchList::Projects, "RESEARCH");
    assert_eq!(
        agent_names(&app),
        ["Drafter"],
        "a matching project's agents"
    );

    app.set_list_search(SearchList::Roster, "EXP");
    assert_eq!(app.shown_definitions(), [0]);
    app.set_list_search(SearchList::Workflows, "deploy");
    assert_eq!(app.shown_workflows(), [1]);
    app.set_list_search(SearchList::Bench, "DOCS");
    let rows = app.bench_rows();
    let titles: Vec<&str> = (rows.iter())
        .filter_map(|row| match row {
            crate::app::BenchRow::Bench(at) => Some(app.bench().benches[*at].title.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(titles, ["write docs"], "by title");
    assert_eq!(rows.last(), Some(&crate::app::BenchRow::New), "the + last");
    app.set_list_search(SearchList::Integrations, "git");
    assert_eq!(app.shown_integrations(), [0]);
    app.set_list_search(SearchList::Archive, "scout");
    let archived: Vec<_> = (app.archive_rows().into_iter())
        .filter_map(|row| match row {
            crate::app::ArchiveRow::Agent { index } => Some(index),
            crate::app::ArchiveRow::Day(_) => None,
        })
        .collect();
    assert_eq!(archived, [1]);

    app.open_vault();
    let entry = |name: &str| VaultEntryView {
        name: name.to_string(),
        ..VaultEntryView::default()
    };
    app.process_command(UiCommand::SetVault(Box::new(VaultView {
        entries: vec![entry("otoy.login"), entry("notes.pin")],
        ..VaultView::default()
    })));
    app.set_list_search(SearchList::Vault, "NOTES");
    assert_eq!(app.shown_vault_entries(), [1]);
}

#[test]
fn an_empty_query_shows_everything_and_a_miss_shows_nothing() {
    let (mut app, _rx) = stocked();
    app.set_list_search(SearchList::Channels, "nothing like it");
    assert!(channel_slugs(&app).is_empty());
    app.set_list_search(SearchList::Roster, "nothing like it");
    assert!(app.shown_definitions().is_empty());
    app.set_list_search(SearchList::Channels, "");
    assert_eq!(channel_slugs(&app), ["zode", "docs", "Zebra"]);
    app.set_list_search(SearchList::Roster, "  ");
    assert_eq!(app.shown_definitions(), [0, 1]);
}

#[test]
fn a_query_with_no_match_says_so_quietly() {
    let (mut app, _rx) = stocked();
    for tab in [AgentsTab::Channels, AgentsTab::Roster, AgentsTab::Workflows] {
        app.show_agents_tab(tab);
        let list = app.searched_list().expect("a search");
        app.set_list_search(list, "qqq");
        let screen = draw(&mut app);
        assert!(
            screen.contains(crate::view::NO_MATCHES),
            "{tab:?}:\n{screen}"
        );
    }
}

#[test]
fn typing_in_the_search_row_filters_the_list_and_esc_empties_it() {
    let (mut app, _rx) = stocked();
    app.show_agents_tab(AgentsTab::Channels);
    let at = search_cell(&mut app);
    press(&mut app, at);
    assert!(app.typing_in_search());
    type_text(&mut app, "do");
    assert_eq!(channel_slugs(&app), ["docs"]);
    assert!(app.input.text.is_empty(), "nothing reaches the chat input");
    let screen = draw(&mut app);
    assert!(screen.contains("⌕  do"), "{screen}");
    app.handle_key(key(KeyCode::Backspace));
    assert_eq!(channel_slugs(&app), ["zode", "docs"], "\"d\" now");
    app.handle_key(key(KeyCode::Esc));
    assert!(!app.typing_in_search());
    assert_eq!(app.list_search(SearchList::Channels).text, "");
    assert_eq!(channel_slugs(&app).len(), 3);
}

#[test]
fn ctrl_a_selects_the_query_and_typing_replaces_it() {
    let (mut app, _rx) = stocked();
    app.show_agents_tab(AgentsTab::Channels);
    let at = search_cell(&mut app);
    press(&mut app, at);
    type_text(&mut app, "do");
    let ctrl_a = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL);
    app.handle_key(ctrl_a);
    assert!(app.typing_in_search(), "Ctrl+A stays in the search row");
    let field = app.search_field(SearchList::Channels);
    assert_eq!(field.selection, Some(0..2), "the whole query");
    type_text(&mut app, "z");
    assert_eq!(app.list_search(SearchList::Channels).text, "z");
    assert_eq!(channel_slugs(&app), ["zode", "Zebra"]);
}

#[test]
fn enter_leaves_the_search_row_keeping_the_query() {
    let (mut app, _rx) = stocked();
    app.show_agents_tab(AgentsTab::Roster);
    let at = search_cell(&mut app);
    press(&mut app, at);
    type_text(&mut app, "rev");
    app.handle_key(key(KeyCode::Enter));
    assert!(!app.typing_in_search());
    assert_eq!(app.shown_definitions(), [1]);
    type_text(&mut app, "x");
    assert_eq!(app.list_search(SearchList::Roster).text, "rev");
    assert_eq!(app.input.text, "x", "keys go to the chat input again");
}

#[test]
fn a_press_elsewhere_leaves_the_search_row_keeping_the_query() {
    let (mut app, _rx) = stocked();
    app.show_agents_tab(AgentsTab::Channels);
    let at = search_cell(&mut app);
    press(&mut app, at);
    type_text(&mut app, "z");
    press(&mut app, (100, 20));
    assert!(!app.typing_in_search());
    assert_eq!(channel_slugs(&app), ["zode", "Zebra"]);
}

#[test]
fn a_paste_goes_into_the_search_row_on_one_line() {
    let (mut app, _rx) = stocked();
    app.show_agents_tab(AgentsTab::Channels);
    let at = search_cell(&mut app);
    press(&mut app, at);
    app.handle_paste("ze\nbra");
    assert_eq!(app.list_search(SearchList::Channels).text, "ze bra");
    assert!(app.input.text.is_empty());
}

#[test]
fn each_tab_keeps_its_own_query_and_switching_tabs_leaves_the_row() {
    let (mut app, _rx) = stocked();
    app.show_agents_tab(AgentsTab::Channels);
    let at = search_cell(&mut app);
    press(&mut app, at);
    type_text(&mut app, "zo");
    app.show_agents_tab(AgentsTab::Roster);
    assert!(!app.typing_in_search(), "switching tabs leaves the row");
    assert_eq!(app.shown_definitions(), [0, 1], "AGENTS has its own query");
    app.show_agents_tab(AgentsTab::Channels);
    assert_eq!(app.list_search(SearchList::Channels).text, "zo");
    assert_eq!(channel_slugs(&app), ["zode"]);
}

/// The open dialog's title.
fn dialog_title(app: &App) -> Option<String> {
    app.open_form().map(|open| open.kind.form().title())
}

#[test]
fn every_plus_opens_its_tabs_new_dialog() {
    let (mut app, mut rx) = stocked();
    app.show_agents_tab(AgentsTab::Channels);
    let at = plus_cell(&mut app);
    press(&mut app, at);
    assert_eq!(app.modal(), Some(ModalKind::Dialog(Dialog::Form)));
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.modal(), None);

    app.show_agents_tab(AgentsTab::Roster);
    while rx.try_recv().is_ok() {}
    let at = plus_cell(&mut app);
    press(&mut app, at);
    assert_eq!(dialog_title(&app).as_deref(), Some("NEW AGENT"));
    app.handle_key(key(KeyCode::Esc));
    assert!(rx.try_recv().is_err(), "Esc sends nothing");

    app.show_agents_tab(AgentsTab::Workflows);
    let at = plus_cell(&mut app);
    press(&mut app, at);
    assert_eq!(dialog_title(&app).as_deref(), Some("NEW WORKFLOW"));
    app.handle_key(key(KeyCode::Esc));

    app.show_agents_tab(AgentsTab::Bench);
    let at = plus_cell(&mut app);
    press(&mut app, at);
    assert_eq!(app.bench.mode, Some(BenchMode::Form));
}

#[test]
fn the_projects_plus_asks_for_a_new_projects_folder() {
    let (mut app, _rx) = stocked();
    app.show_agents_tab(AgentsTab::Projects);
    let at = plus_cell(&mut app);
    press(&mut app, at);
    assert_eq!(app.state(), AppState::Form);
    assert_eq!(dialog_title(&app).as_deref(), Some("NEW PROJECT"));
    // "Browse folders…" opens the browser over it.
    app.handle_key(key(KeyCode::Tab));
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.state(), AppState::SelectingFolder);
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.state(), AppState::Form, "back to NEW PROJECT");
}

#[test]
fn archive_and_integrations_have_no_plus() {
    let (mut app, _rx) = stocked();
    for tab in [AgentsTab::Archive, AgentsTab::Integrations] {
        app.show_agents_tab(tab);
        draw(&mut app);
        assert!(app.areas.list_search.is_some(), "{tab:?} has a search row");
        let screen = draw(&mut app);
        let row = screen
            .lines()
            .find(|line| line.contains("⌕  Search"))
            .expect("the search row");
        let left: String = row.chars().take(40).collect();
        assert!(!left.contains('+'), "{tab:?}: {left:?}");
    }
}
