//! A todo the user deletes or rewords by hand, from the to-do drawer's
//! right-click menu.

use super::*;
use aura_exec_tools::todo::{TodoItem, TodoStatus};
use aura_ui::events::{TodoChange, TodoEdit};

fn item(id: &str, content: &str) -> TodoItem {
    TodoItem {
        id: id.to_string(),
        content: content.to_string(),
        status: TodoStatus::Pending,
        assignee: None,
        proof: None,
        needs_user: None,
        after: None,
        paths: Vec::new(),
    }
}

fn edit(agent: AgentId, todo_id: &str, change: TodoChange) -> UiEvent {
    UiEvent::EditTodo(TodoEdit {
        agent_id: agent.to_hex(),
        todo_id: todo_id.to_string(),
        change,
    })
}

/// The contents of the last list `commands` sent.
fn last_list(commands: &mut mpsc::Receiver<UiCommand>) -> Option<Vec<String>> {
    drain(commands)
        .into_iter()
        .rev()
        .find_map(|(_, c)| match c {
            UiCommand::SetTodos(todos) => Some(todos.into_iter().map(|t| t.content).collect()),
            _ => None,
        })
}

#[tokio::test]
async fn an_agent_at_rest_has_its_todo_deleted_and_reworded_and_is_told() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut state = loop_state(&fixture, &mut b);
    let session = state.idle.get_mut(&first).unwrap();
    session.messages = vec![
        aura_model::Message::user("fix the parser"),
        aura_model::Message::assistant("On it."),
    ];
    session.todos = vec![item("1", "Parse"), item("2", "Test")];

    handle_ui_event(&mut state, edit(first, "1", TodoChange::Delete), &links).await;
    assert_eq!(last_list(&mut commands), Some(vec!["Test".to_string()]));
    let reworded = TodoChange::Content("Test \"all\" of it".to_string());
    handle_ui_event(&mut state, edit(first, "2", reworded), &links).await;
    assert_eq!(
        last_list(&mut commands),
        Some(vec!["Test \"all\" of it".to_string()])
    );

    let session = &state.idle[&first];
    assert_eq!(session.todos, vec![item("2", "Test \"all\" of it")]);
    let told = session.messages[2..]
        .iter()
        .map(aura_model::Message::text_content)
        .collect::<Vec<_>>();
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(told[0].contains("deleted to-do 1"), "{told:?}");
    assert!(told[1].contains("reworded to-do 2"), "{told:?}");
    let mut rebuilt = vec![item("1", "Parse"), item("2", "Test")];
    for text in &told {
        if let Some(next) = aura_exec_tools::todo::apply_reports(&rebuilt, text) {
            rebuilt = next;
        }
    }
    assert_eq!(rebuilt, session.todos, "the notes replay to the same list");
}

#[tokio::test]
async fn deleting_the_last_todo_survives_session_restore() {
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut state = loop_state(&fixture, &mut b);
    let session = state.idle.get_mut(&first).unwrap();
    session.todos = vec![item("1", "Parse")];
    session.try_save_checkpoint().await.unwrap();

    handle_ui_event(&mut state, edit(first, "1", TodoChange::Delete), &links).await;

    let session = state.idle.get_mut(&first).unwrap();
    let saved = session
        .checkpoints
        .as_ref()
        .unwrap()
        .load_current(first)
        .unwrap();
    session.reset();
    session.restore(saved);
    assert!(session.todos.is_empty());
    assert!(session
        .messages
        .last()
        .unwrap()
        .text_content()
        .contains("<todo_deleted"));
}

#[tokio::test]
async fn failed_delete_returns_the_original_list_and_warns_the_agent() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut state = loop_state(&fixture, &mut b);
    let session = state.idle.get_mut(&first).unwrap();
    let mut original = vec![item("1", "Parse"), item("2", "Test")];
    original[0].needs_user = Some("Choose a format".into());
    session.todos = original.clone();
    session.try_save_checkpoint().await.unwrap();
    let checkpoints = session.checkpoints.clone().unwrap();
    // A regular file cannot hold a sessions subdirectory, even when run as root.
    let blocked = fixture.workspace.join("not-a-directory");
    std::fs::write(&blocked, "fixture").unwrap();
    session.checkpoints = Some(crate::session_checkpoint::Checkpoints::new(&blocked));

    handle_ui_event(&mut state, edit(first, "1", TodoChange::Delete), &links).await;

    let session = &state.idle[&first];
    assert_eq!(session.todos, original);
    assert!(session.messages.is_empty());
    assert_eq!(checkpoints.load_current(first).unwrap().todos, original);
    let replies = drain(&mut commands);
    let target = Some(first.to_hex());
    assert!(replies.iter().any(|(agent, cmd)| agent == &target
        && matches!(cmd,
        UiCommand::SetTodos(list) if list.len() == 2 && list[0].content == "Parse (needs you: Choose a format)")));
    assert!(replies.iter().any(|(agent, cmd)| agent == &target
        && matches!(cmd,
        UiCommand::ShowWarning(text) if text.contains("Could not save"))));
    assert!(replies.iter().any(|(agent, cmd)| agent == &target
        && matches!(cmd,
        UiCommand::TodoDeleteFinished(id) if id == "1")));
}

#[tokio::test]
async fn an_edit_that_changes_nothing_sends_the_list_back() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut state = loop_state(&fixture, &mut b);
    state.idle.get_mut(&first).unwrap().todos = vec![item("1", "Parse")];

    handle_ui_event(&mut state, edit(first, "9", TodoChange::Delete), &links).await;

    assert_eq!(last_list(&mut commands), Some(vec!["Parse".to_string()]));
    assert!(state.idle[&first].messages.is_empty(), "nobody is told");
}

#[tokio::test]
async fn an_agent_not_open_here_is_not_changed_and_the_user_is_told() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let second = fixture.second;
    let mut state = loop_state(&fixture, &mut b);
    assert!(!state.idle.contains_key(&second));

    handle_ui_event(&mut state, edit(second, "1", TodoChange::Delete), &links).await;

    let replies = drain(&mut commands);
    let target = Some(second.to_hex());
    assert!(
        replies.iter().any(|(agent, command)| {
            agent == &target && matches!(command, UiCommand::TodoDeleteFinished(id) if id == "1")
        }),
        "NotNow must release the pending delete for the addressed agent"
    );
    let warned = replies.into_iter().any(|(agent, c)| {
        agent == target && matches!(c, UiCommand::ShowWarning(text) if text == crate::event_loop::ui_events::todos::NOT_NOW)
    });
    assert!(warned);
}
