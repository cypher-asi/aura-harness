//! A member's new, other task starts on a fresh conversation: the old one
//! is put away (it can be resumed), and the chat says so.

use super::*;

#[tokio::test]
async fn a_fresh_task_starts_a_new_conversation_and_keeps_the_old_one_resumable() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let first = fixture.first;
    let mut state = loop_state(&fixture, &mut b);
    let mut session = state.idle.remove(&first).unwrap();
    session.messages = vec![aura_model::Message::user("the old task")];
    session.messages.extend(super::restart::tool_exchange("t1"));
    session.todos = vec![todo("Finish the old task")];
    session.started_ms = 1_000;
    session.save_checkpoint().await;

    crate::event_loop::inbox::fresh::fresh_local(&state, &mut session, first).await;

    assert!(session.messages.is_empty(), "a fresh conversation");
    assert!(session.todos.is_empty());
    state.idle.insert(first, session);
    assert!(open_again(&fixture, first).messages.is_empty());
    let shown = drain(&mut commands);
    assert!(shown.iter().any(|(_, c)| matches!(
        c,
        UiCommand::ShowMessage(m) if m.content == crate::event_loop::inbox::fresh::FRESH_NOTE
    )));
    assert!(shown
        .iter()
        .any(|(_, c)| matches!(c, UiCommand::SetTodos(todos) if todos.is_empty())));

    handlers::handle_resume(&mut state, first, Some(1)).await;
    assert_eq!(
        state.idle[&first].messages.len(),
        3,
        "the old task can be resumed"
    );
}
