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
