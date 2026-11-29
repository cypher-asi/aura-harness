//! Memories as kernel records: a turn keeps one with `remember`, and the
//! agent's next turn lists it in its system prompt.

use super::*;
use aura_store_db::ReadStore;

#[tokio::test]
async fn a_remembered_fact_is_a_kernel_record_and_the_next_turn_lists_it() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let agent = fixture.first;
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    state.hub.set_permissions(agent, yolo());

    turn(
        &mut state,
        &mut done,
        &links,
        agent,
        "remember that the API runs on port 8080",
    )
    .await;
    let memories = fixture.store.list_memories(agent).unwrap();
    let texts: Vec<&str> = memories.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(texts, ["the API runs on port 8080"]);
    assert_eq!(memories[0].tags, ["told"]);
    let records = record_of(&state, agent);
    let memory_entries: Vec<u64> = records
        .iter()
        .filter(|e| e.tx.memory_payload().is_some())
        .map(|e| e.seq)
        .collect();
    assert_eq!(memory_entries.len(), 1, "one kernel transaction");
    let payload = records.iter().find_map(|e| e.tx.memory_payload()).unwrap();
    assert!(payload.turn.is_some(), "it names the turn it was made in");

    // The MEMORY tab hears of it as it is recorded.
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let heard = drain(&mut commands).into_iter().any(|(_, command)| {
        matches!(command, UiCommand::Memories(ref log) if !log.all && log.agent_id == agent.to_hex())
    });
    assert!(heard, "the UI got the memory tx");
    // And gets every memory tx when the panels fill for the agent.
    state.fill_side_panels(agent);
    let all = all_memories_sent(&mut commands).await;
    assert_eq!(all, Some(1), "all memories sent");

    turn(&mut state, &mut done, &links, agent, "what port?").await;
    let sent = fixture.sent_by(agent);
    let last = sent.last().unwrap();
    assert!(last.system.contains("<agent_memories>"), "{}", last.system);
    assert!(last.system.contains("the API runs on port 8080"));
}

/// How many memory txs the UI is sent when it gets all of the agent's,
/// waiting up to two seconds for them.
async fn all_memories_sent(commands: &mut mpsc::Receiver<UiCommand>) -> Option<usize> {
    for _ in 0..100 {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        let all = drain(commands)
            .into_iter()
            .find_map(|(_, command)| match command {
                UiCommand::Memories(log) if log.all => Some(log.txs.len()),
                _ => None,
            });
        if all.is_some() {
            return all;
        }
    }
    None
}
