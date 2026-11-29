//! Memories as kernel records: a turn keeps one with `remember`, and the
//! agent's next turn lists it in its system prompt.

use super::*;
use aura_store_db::ReadStore;

#[tokio::test]
async fn a_remembered_fact_is_a_kernel_record_and_the_next_turn_lists_it() {
    let (fixture, _commands) = fixture();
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

    turn(&mut state, &mut done, &links, agent, "what port?").await;
    let sent = fixture.sent_by(agent);
    let last = sent.last().unwrap();
    assert!(last.system.contains("<agent_memories>"), "{}", last.system);
    assert!(last.system.contains("the API runs on port 8080"));
}
