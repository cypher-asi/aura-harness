//! The sidekick's edit ghosted over the note while its `edit_note` call
//! streams, and the selection toolbar.

use super::ime::{drawn, row_text};
use super::sidekick::chatting;
use super::*;
use aura_ui::events::ToolData;
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;

fn switch_on(app: &mut App) {
    app.process_command(UiCommand::Notes(NotesUpdate::EditSwitch {
        note: note("Plan.md"),
        on: true,
    }));
}

fn stream(app: &mut App, args: &str) {
    app.process_command(UiCommand::ShowTool(ToolData {
        id: "t1".into(),
        name: "edit_note".into(),
        args: "{".into(),
    }));
    app.process_command(UiCommand::UpdateToolArgs {
        id: "t1".into(),
        args: args.into(),
    });
}

/// The cell showing `text` first, on the screen of `buffer`.
fn cell_of(buffer: &Buffer, text: &str) -> Option<(u16, u16)> {
    (0..buffer.area.height).find_map(|y| {
        let row = row_text(buffer, y);
        let at = row.find(text)?;
        let x = unicode_width::UnicodeWidthStr::width(&row[..at]);
        Some((u16::try_from(x).ok()?, y))
    })
}

#[test]
fn a_streaming_edit_shows_struck_and_new_text_and_changes_nothing() {
    let (mut app, mut rx, _) = chatting();
    switch_on(&mut app);
    edits(&mut rx);
    stream(
        &mut app,
        r#"{"command":"str_replace","old_str":"- a","new_str":"- A, then"#,
    );
    let buffer = drawn(&mut app);
    let (old_x, old_y) = cell_of(&buffer, "- a- A, then").expect("both shown");
    for x in old_x..old_x + 3 {
        assert!(
            buffer[(x, old_y)].modifier.contains(Modifier::CROSSED_OUT),
            "the old text is struck at {x}"
        );
    }
    assert!(!buffer[(old_x + 3, old_y)]
        .modifier
        .contains(Modifier::CROSSED_OUT));
    assert_eq!(note_text(&app), "# Plan\n- a\n", "the note holds no ghost");
    assert!(edits(&mut rx).is_empty(), "the session hears nothing");
    // Done: the ghost goes; the edit itself comes from the session.
    app.process_command(UiCommand::CompleteTool {
        id: "t1".into(),
        result: "edited".into(),
        success: true,
    });
    assert!(!screen(&mut app).contains("- A, then"));
}

#[test]
fn no_ghost_while_the_switch_is_off() {
    let (mut app, _rx, _) = chatting();
    stream(&mut app, r#"{"command":"append","text":"- c"#);
    assert!(!screen(&mut app).contains("- c"));
    switch_on(&mut app);
    assert!(screen(&mut app).contains("- c"));
}

/// `Plan.md` holding `text` open with its first `chars` chars selected.
fn selecting(text: &str, chars: usize) -> (App, Receiver<UiEvent>) {
    let (mut app, rx) = editing(text);
    for _ in 0..chars {
        app.notes_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT));
    }
    screen(&mut app);
    (app, rx)
}

fn press(app: &mut App, action: toolbar::ToolbarAction) {
    let (rect, _) = *app
        .shell
        .notes
        .toolbar
        .iter()
        .find(|(_, a)| *a == action)
        .expect("the button is drawn");
    crate::app::tests_support::click(app, rect.x, rect.y);
}

#[test]
fn a_selection_shows_the_toolbar_and_b_bolds_it() {
    let (mut app, mut rx) = selecting("call ana about it", 4);
    let shown = screen(&mut app);
    assert!(shown.contains(" B  I  U  </>  Copy  Ask "), "{shown}");
    press(
        &mut app,
        toolbar::ToolbarAction::Wrap(aura_core_notes::commands::Wrap::Bold),
    );
    assert_eq!(note_text(&app), "**call** ana about it");
    assert_eq!(edits(&mut rx).len(), 1, "one edit, as Ctrl+B makes");
}

#[test]
fn the_toolbar_sits_over_the_selection_or_under_it_at_the_top() {
    let (app, _rx) = selecting("top line", 3);
    let editor = app.shell.notes.editor_area.unwrap();
    let (bar, _) = app.shell.notes.toolbar[0];
    assert_eq!(bar.y, editor.y + 1, "under the first row");
    let (mut app, _rx) = selecting("first\nsecond line", 0);
    app.notes_key(key(KeyCode::Down));
    app.notes_key(key(KeyCode::Home));
    for _ in 0..6 {
        app.notes_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT));
    }
    screen(&mut app);
    let editor = app.shell.notes.editor_area.unwrap();
    let (bar, _) = app.shell.notes.toolbar[0];
    assert_eq!(bar.y, editor.y, "over the second row");
}

#[test]
fn no_toolbar_without_a_selection_or_the_keys() {
    let (app, _rx) = selecting("text", 0);
    assert!(app.shell.notes.toolbar.is_empty());
    let (mut app, _rx) = selecting("text", 2);
    assert!(!app.shell.notes.toolbar.is_empty());
    app.shell.notes.focus = NotesFocus::List;
    screen(&mut app);
    assert!(app.shell.notes.toolbar.is_empty());
}

#[test]
fn copy_copies_the_selection_and_ask_quotes_it_to_the_sidekick() {
    let (mut app, mut rx) = selecting("call ana\nabout it", 8);
    press(&mut app, toolbar::ToolbarAction::Copy);
    assert_eq!(app.select.copy_pending_text.as_deref(), Some("call ana"));
    screen(&mut app);
    press(&mut app, toolbar::ToolbarAction::Ask);
    assert!(requests(&mut rx).contains(&NotesRequest::NewChat(note("Plan.md"))));
    let agent = "cd".repeat(32);
    app.process_command(UiCommand::Notes(NotesUpdate::ChatStarted {
        note: note("Plan.md"),
        agent: agent.clone(),
    }));
    app.cmd_set_active_agent(&agent);
    screen(&mut app);
    assert_eq!(app.input(), "> call ana\n\n");
    assert_eq!(app.shell.notes.focus, NotesFocus::Sidekick);
}

fn with_channels(app: &mut App) {
    let channel =
        |id: &str, slug: &str, title: &str, coordinator: &str| aura_ui::events::ChannelSummary {
            id: id.into(),
            slug: slug.into(),
            title: title.into(),
            coordinator_id: coordinator.into(),
            ..aura_ui::events::ChannelSummary::default()
        };
    app.process_command(UiCommand::SetChannels(vec![
        channel("c1", "general", "General", "cg"),
        channel("c2", "notes-team", "Notes team", "cn"),
    ]));
}

#[test]
fn c_sends_the_note_open_to_the_channel_typed() {
    let (mut app, mut rx) = editing("# Plan\n- a\n");
    with_channels(&mut app);
    app.shell.notes.focus = NotesFocus::List;
    app.notes_key(key(KeyCode::Char('c')));
    assert!(screen(&mut app).contains("\u{2192} #general"));
    for c in "team".chars() {
        app.notes_key(key(KeyCode::Char(c)));
    }
    assert!(screen(&mut app).contains("\u{2192} #notes-team"));
    events(&mut rx);
    app.notes_key(key(KeyCode::Enter));
    let sent = events(&mut rx).into_iter().find_map(|event| match event {
        UiEvent::UserMessage { agent_id, text, .. } => Some((agent_id, text)),
        _ => None,
    });
    let (to, text) = sent.expect("the note went out");
    assert_eq!(to, "cn", "to the channel's coordinator");
    assert!(text.starts_with("Shared from Notes: Plan"), "{text}");
    assert!(text.contains("<file name=\"Plan.md\">\n# Plan\n- a\n</file>"));
    assert_eq!(app.shell.notes.focus, NotesFocus::List);
}

#[test]
fn ctrl_shift_s_asks_from_the_note_and_tab_steps_through_the_channels() {
    let (mut app, mut rx) = editing("text");
    with_channels(&mut app);
    app.notes_key(KeyEvent::new(
        KeyCode::Char('S'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    ));
    assert!(matches!(app.shell.notes.focus, NotesFocus::Field(_)));
    app.notes_key(key(KeyCode::Tab));
    assert!(screen(&mut app).contains("\u{2192} #notes-team\u{258f}"));
    app.notes_key(key(KeyCode::Tab));
    assert!(screen(&mut app).contains("\u{2192} #general"));
    app.notes_key(key(KeyCode::Esc));
    assert!(!events(&mut rx)
        .iter()
        .any(|e| matches!(e, UiEvent::UserMessage { .. })));
}

#[test]
fn with_no_channel_it_says_so() {
    let (mut app, _rx) = editing("text");
    app.shell.notes.focus = NotesFocus::List;
    app.notes_key(key(KeyCode::Char('c')));
    assert_eq!(app.shell.notes.focus, NotesFocus::List);
    assert!(screen(&mut app).contains("no channel to send to"));
}
