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
