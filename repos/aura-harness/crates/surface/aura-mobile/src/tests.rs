use super::*;

fn save_request(app: &mut App, draft: &str) -> Command {
    app.edit(Field::Composer, draft.into());
    let command = Command {
        id: Uuid::new_v4(),
        agent: app.agent.clone(),
        action: Action::SaveDraft {
            uploads: vec![],
            text: draft.into(),
            version: 0,
        },
    };
    app.pending = Some((command.clone(), draft.into()));
    command
}

#[test]
fn confirmation_rebases_text_typed_while_a_save_was_in_flight() {
    let mut app = App::preview();
    let cmd = save_request(&mut app, "First");
    app.edit(Field::Composer, "First draft".into());
    app.accepted(cmd.id);
    assert_eq!(app.value(Field::Composer), "First draft");
    assert_eq!(app.edits[&app.agent].version, 1);
    app.flush(true);
    assert_eq!(app.account.agents[&app.agent].draft.text, "First draft");
}

#[test]
fn stale_draft_requires_a_choice_before_autosave() {
    let mut app = App::preview();
    let cmd = save_request(&mut app, "Mine");
    app.account.agents.get_mut(&app.agent).unwrap().draft = Draft {
        uploads: vec![],
        version: 1,
        text: "Shared".into(),
    };
    app.conflict(&cmd);
    app.flush(true);
    assert_eq!(app.account.agents[&app.agent].draft.text, "Shared");
    assert_eq!(app.value(Field::Composer), "Mine");
    app.activate(Tap::KeepEdit);
    assert_eq!(app.account.agents[&app.agent].draft.text, "Mine");
    app.edit(Field::Composer, "Obsolete".into());
    app.activate(Tap::UseShared);
    assert_eq!(app.value(Field::Composer), "Mine");
}

#[test]
fn files_stay_with_their_chat_and_can_send_without_text() {
    let mut app = App::preview();
    app.activate(Tap::Channel("engineering".into()));
    app.attach("build.log", "text/plain", b"build complete");
    app.activate(Tap::Channel("design".into()));
    assert!(app.files().is_empty());
    app.activate(Tap::Channel("engineering".into()));
    assert_eq!(app.files().len(), 1);
    app.activate(Tap::Send);
    assert!(app.files().is_empty());
}

#[test]
fn selecting_a_thinking_level_leaves_the_message_and_attachment_in_place() {
    let mut app = App::preview();
    app.activate(Tap::Channel("engineering".into()));
    app.edit(Field::Composer, "Review this".into());
    app.attach("notes.txt", "text/plain", b"notes");
    app.activate(Tap::Configure(aura_client::composer::Preference::Thinking(
        "high".into(),
    )));
    assert_eq!(
        app.account.agents[&app.agent].thinking_level.as_deref(),
        Some("high")
    );
    assert_eq!(app.value(Field::Composer), "Review this [file 1]");
    assert_eq!(app.files()[0].name, "notes.txt");
}

#[test]
fn local_commands_open_the_view_without_sending_a_chat_turn() {
    let mut app = App::preview();
    let before = app.account.agents[&app.agent].messages.len();
    app.edit(Field::Composer, "/history".into());
    app.activate(Tap::Send);
    assert_eq!(app.screen, Screen::History);
    assert_eq!(app.account.agents[&app.agent].messages.len(), before);
}

#[test]
fn deleting_a_chip_drops_only_its_bytes_and_later_labels_stay_stable() {
    let mut app = App::preview();
    app.attach("a.txt", "text/plain", b"a");
    app.attach("b.txt", "text/plain", b"b");
    assert_eq!(app.value(Field::Composer), "[file 1] [file 2]");
    app.edit(Field::Composer, "[file 2]".into());
    app.attach("c.txt", "text/plain", b"c");
    assert_eq!(app.value(Field::Composer), "[file 2] [file 3]");
    assert_eq!(app.files()[0].name, "b.txt");
    app.edit(Field::Composer, "[file 2] [file 3".into());
    assert_eq!(app.value(Field::Composer), "[file 2] ");
    assert_eq!(app.files().len(), 1);
}
