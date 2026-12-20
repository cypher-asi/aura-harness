//! A failed node update is kept and told, and a later one that works
//! clears it; a node held back because a turn may run there is neither.

use super::updates::old_node_and_a_build;
use super::*;
use crate::fleet::INSTALL_BINARY;

#[tokio::test]
async fn a_failed_update_is_kept_and_told_and_a_later_success_clears_it() {
    let (hub, fake, _dir, agent, _installed, _said) = old_node_and_a_build().await;
    let hex = agent.to_hex();
    hub.take_update_notices();
    // The install fails on the machine.
    let inner = fake.exec_handler().expect("the fixture's handler");
    let passed = Arc::clone(&inner);
    fake.on_exec(Arc::new(move |machine, command, stdin| {
        if command == INSTALL_BINARY {
            return crate::ExecOutput {
                exit_code: 1,
                stdout: Vec::new(),
                stderr: b"disk full".to_vec(),
            };
        }
        passed(machine, command, stdin)
    }));
    hub.current_node(&hex, &BootReporter::none())
        .await
        .expect("the old node still runs the turn");
    let why = hub.update_failure(&hex).expect("the failure is kept");
    let told = hub.take_update_notices();
    assert_eq!(told.len(), 1, "told once");
    let notice = &told[0];
    assert_eq!(notice.agent, hex);
    assert_eq!(notice.failed.as_deref(), Some(why.as_str()));

    // The same failure again is not told twice.
    hub.current_node(&hex, &BootReporter::none())
        .await
        .expect("node");
    assert!(hub.take_update_notices().is_empty(), "nothing new to tell");

    // The install works now: the failure goes.
    fake.on_exec(inner);
    hub.current_node(&hex, &BootReporter::none())
        .await
        .expect("node");
    assert_eq!(hub.update_failure(&hex), None);
    let cleared = hub.take_update_notices();
    assert_eq!(cleared.len(), 1, "the clear is told");
    assert_eq!(cleared[0].failed, None);
}

#[tokio::test]
async fn a_node_held_back_keeps_what_was_kept() {
    let (hub, _fake, _dir, agent, _installed, said) = old_node_and_a_build().await;
    let hex = agent.to_hex();
    hub.take_update_notices();
    *said.lock() = Some(vec![aura_core_protocol::cloud::MeshProcess {
        id: "turn-1".into(),
        agent_id: hex.clone(),
        label: "a turn".into(),
        status: "running".into(),
        started_ms: now_ms(),
        kind: None,
        run_id: None,
        parent: None,
        name: None,
    }]);
    hub.current_node(&hex, &BootReporter::none())
        .await
        .expect("node");
    assert_eq!(hub.update_failure(&hex), None, "held back is no failure");
    assert!(hub.take_update_notices().is_empty());
}

/// A managed slot runs the release the Aura API pinned at its launch and
/// takes no build from a hub. Trying anyway failed on every turn, and the
/// row showed an update failure nothing could clear.
#[tokio::test]
async fn a_managed_slots_node_is_never_updated_from_the_hub() {
    let (mut hub, _fake, dir, agent, installed, _said) = old_node_and_a_build().await;
    let hex = agent.to_hex();
    let provider = crate::managed::runner_fixture(&dir, "http://127.0.0.1:9");
    Arc::get_mut(&mut hub).expect("one hub").managed = Some(Arc::new(provider));
    // A failure kept from before, as a hub that tried once holds.
    hub.record_update(
        &hex,
        crate::hub::update_outcome::Outcome::Failed("refused".into()),
    );
    hub.take_update_notices();

    let restarted = hub.update_outdated_node(&hex, &BootReporter::none()).await;
    assert!(!restarted);
    let put = installed.load(std::sync::atomic::Ordering::SeqCst);
    assert!(!put, "no build was put on it");
    assert_eq!(hub.update_failure(&hex), None, "and no failure is shown");
    let told = hub.take_update_notices();
    assert_eq!(told.len(), 1, "the row is told the mark is gone");
    assert_eq!(told[0].failed, None);
}
