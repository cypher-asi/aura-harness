//! A store that refuses an agent's turns (`AURA_DB_MODE=primary`: the
//! agent is read-only on this device, or too much waits to sync) keeps
//! the turn from starting, and the chat says why.

use super::*;

/// Refuses one agent, as primary mode's status does a read-only one.
struct Refuses(AgentId);

impl aura_store_db::WriteGate for Refuses {
    fn refuse_append(&self, agent_id: AgentId) -> Option<String> {
        (agent_id == self.0).then(|| "another device is writing it in Postgres".to_string())
    }
}

#[tokio::test]
async fn a_refused_agent_starts_no_turn_and_is_told_why() {
    let (fixture, mut commands) = fixture();
    let first = fixture.first;
    fixture
        .store
        .set_write_gate(Arc::new(Refuses(first)))
        .unwrap();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);

    handle_ui_event(&mut state, message(first, "hello", true), &links).await;
    assert!(!state.hub.is_running(first));
    assert_eq!(state.in_flight, 0);
    let commands = drain(&mut commands);
    let warned = commands.iter().any(|(to, command)| {
        to.as_deref() == Some(first.to_hex().as_str())
            && matches!(command, UiCommand::ShowWarning(text)
                if text.contains("didn't start: another device is writing it"))
    });
    assert!(warned, "{commands:?}");
    assert_eq!(
        completed(&commands, first),
        1,
        "the chat isn't left waiting"
    );
    assert!(
        !commands
            .iter()
            .any(|(_, c)| matches!(c, UiCommand::TurnStarted { .. })),
        "no turn started"
    );
    use aura_store_db::ReadStore as _;
    assert_eq!(fixture.store.get_head_seq(first).unwrap(), 0);
}
