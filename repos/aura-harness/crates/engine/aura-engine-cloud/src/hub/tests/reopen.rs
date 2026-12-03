//! A cloud member taken back up after Aura reopened is its follow's alone
//! from the follow's first step: no second follow starts for it, and no
//! other copy of its record runs, until its turn is settled
//! ([`crate::hub::reopen`]).

use super::reconnects::{answer_claims, mark, place_on};
use super::*;
use crate::MachineStatus;
use std::time::Duration;

#[tokio::test]
async fn a_followed_turn_is_owned_from_its_first_step_until_it_is_settled() {
    let (hub, fake, _dir) = hub();
    // The node can't be reached yet: the follow waits to try again.
    answer_claims(&fake, true);
    hub.set_reconnect_delays(vec![Duration::from_secs(60)]);
    let agent = AgentId::generate();
    place_on(&hub, &fake, agent, "aura-sc01-0201", MachineStatus::Running).await;
    hub.mark_turn(agent, mark("run-21"));
    assert_eq!(hub.unfinished_turns().len(), 1);

    let mut rx = hub.follow_turn(agent, mark("run-21"), CancellationToken::new());

    // Before its claim: no second follow is offered the turn, and no
    // other copy of the record starts.
    assert!(
        hub.unfinished_turns().is_empty(),
        "a second follow could start"
    );
    hub.copy_soon(agent);
    hub.sweep();
    assert!(hub.copies.lock().is_empty(), "a copy beside the follow's");

    // The hub stops while it waits: the turn is let go of, its mark kept,
    // and the agent is free for the next hub's follow.
    hub.shutdown();
    let ended = tokio::time::timeout(Duration::from_secs(10), async {
        while rx.recv().await.is_some() {}
    })
    .await;
    assert!(ended.is_ok(), "the follow ends with the hub");
    assert_eq!(
        hub.unfinished_turns()
            .into_iter()
            .map(|(followed, _)| followed)
            .collect::<Vec<_>>(),
        vec![agent],
        "its mark stays for the next follow"
    );
}

#[tokio::test]
async fn an_agent_with_no_turn_followed_is_copied_on_hints() {
    let (hub, fake, _dir) = hub();
    let agent = AgentId::generate();
    place_on(&hub, &fake, agent, "aura-sc01-0202", MachineStatus::Running).await;
    hub.copy_soon(agent);
    assert!(hub.copies.lock().contains_key(&agent), "a copy starts");
    hub.shutdown();
}
