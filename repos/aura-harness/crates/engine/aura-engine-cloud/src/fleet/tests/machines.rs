use super::*;

#[tokio::test]
async fn a_failed_claim_destroys_the_machine() {
    let (fleet, fake, ledger) = fleet(Duration::from_secs(300));
    fake.on_exec(Arc::new(|_, _, _| crate::ExecOutput {
        exit_code: 127,
        stdout: Vec::new(),
        stderr: b"aura: command not found".to_vec(),
    }));
    let err = fleet
        .provision(request("aa", MachineOrigin::Fresh))
        .await
        .expect_err("claim fails");
    assert!(err.to_string().contains("command not found"), "{err}");
    assert!(fake.machine("aura-re36-aa").is_none());
    assert!(!fleet.has("aa"));
    assert_eq!(
        ledger.events("0://cloud/vm/terminal/aa"),
        vec![VmEvent::Created, VmEvent::Error]
    );
}

#[tokio::test]
async fn the_machine_limit_is_checked_first() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    fake.set_machine_limit(1);
    fleet
        .provision(request("aa", MachineOrigin::Fresh))
        .await
        .expect("first fits");
    let err = fleet
        .provision(request("bb", MachineOrigin::Fresh))
        .await
        .expect_err("full");
    assert!(matches!(err, CloudError::MachineLimit { count: 1, max: 1 }));
}

#[tokio::test]
async fn idle_machines_hibernate_and_busy_ones_do_not() {
    let (fleet, fake, ledger) = fleet(Duration::from_millis(1));
    fleet
        .provision(request("aa", MachineOrigin::Fresh))
        .await
        .expect("aa");
    fleet
        .provision(request("bb", MachineOrigin::Fresh))
        .await
        .expect("bb");
    let guard = fleet.begin_work("bb");
    tokio::time::sleep(Duration::from_millis(5)).await;
    let slept = fleet.tick().await;
    assert_eq!(slept, vec!["aa".to_string()]);
    assert_eq!(
        fake.machine("aura-re36-aa").expect("aa").status,
        MachineStatus::Hibernated
    );
    assert_eq!(
        fake.machine("aura-re36-bb").expect("bb").status,
        MachineStatus::Running
    );
    assert_eq!(fleet.view("aa").expect("aa").state, VmState::Hibernated);
    assert!(ledger
        .events("0://cloud/vm/terminal/aa")
        .contains(&VmEvent::Hibernated));
    drop(guard);
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert_eq!(fleet.tick().await, vec!["bb".to_string()]);
}

#[tokio::test]
async fn model_selection_holds_off_idle_sleep_without_masking_a_needed_wake() {
    let (fleet, fake, _) = fleet(Duration::from_secs(30));
    let view = fleet
        .provision(request("aa", MachineOrigin::Fresh))
        .await
        .unwrap();
    let age = || {
        fleet.machines.lock().get_mut("aa").unwrap().idle_since =
            std::time::Instant::now() - Duration::from_secs(31);
    };
    age();
    let due = fleet.idle_machines().pop().unwrap();
    let hold = fleet.hold_for_model(&view).await.unwrap();
    assert!(!fleet.sleep_idle(&due).await);
    drop(hold);
    assert!(fleet.idle_machines().is_empty());
    age();
    assert!(fleet.sleep_idle(&due).await);

    // The model request saw Ready before the idle request won the gate.
    let hold = fleet.hold_for_model(&view).await.unwrap();
    assert_eq!(fleet.view("aa").unwrap().state, VmState::Hibernated);
    fleet.wake_for_model(&view).await.unwrap();
    assert_eq!(
        fake.machine(&view.machine.name).unwrap().status,
        MachineStatus::Running
    );
    age();
    assert!(!fleet.sleep_idle(&due).await);
    drop(hold);
    assert_eq!(fleet.view("aa").unwrap().busy, 0);
    assert!(fleet.idle_machines().is_empty());
}

#[tokio::test]
async fn a_listed_machine_that_gets_work_stays_awake() {
    let (fleet, fake, _) = fleet(Duration::from_millis(1));
    fleet
        .provision(request("aa", MachineOrigin::Fresh))
        .await
        .expect("aa");
    tokio::time::sleep(Duration::from_millis(5)).await;
    let due = fleet.idle_machines();
    assert_eq!(
        due,
        vec![IdleMachine {
            agent: "aa".into(),
            hibernate: true,
            awake: true,
        }]
    );
    let guard = fleet.begin_work("aa");
    assert!(!fleet.sleep_idle(&due[0]).await, "work came in");
    assert_eq!(
        fake.machine("aura-re36-aa").expect("aa").status,
        MachineStatus::Running
    );
    drop(guard);
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert!(fleet.sleep_idle(&due[0]).await);
    assert_eq!(fleet.view("aa").expect("aa").state, VmState::Hibernated);
    assert!(fleet.idle_machines().is_empty(), "asleep already");
}

#[tokio::test]
async fn work_for_a_sleeping_machine_wakes_it_first() {
    let (fleet, fake, ledger) = fleet(Duration::from_millis(1));
    fleet
        .provision(request("aa", MachineOrigin::Fresh))
        .await
        .expect("aa");
    tokio::time::sleep(Duration::from_millis(5)).await;
    fleet.tick().await;
    let view = fleet.ensure_awake("aa").await.expect("wake");
    assert_eq!(view.state, VmState::Ready);
    assert_eq!(
        fake.machine("aura-re36-aa").expect("aa").status,
        MachineStatus::Running
    );
    assert_eq!(fake.calls_matching("Wake(").len(), 1);
    assert!(ledger
        .events("0://cloud/vm/terminal/aa")
        .ends_with(&[VmEvent::Hibernated, VmEvent::Woke]));
}

#[tokio::test]
async fn a_machine_woken_by_a_peer_is_noticed() {
    let (fleet, fake, _) = fleet(Duration::from_millis(1));
    fleet
        .provision(request("aa", MachineOrigin::Fresh))
        .await
        .expect("aa");
    tokio::time::sleep(Duration::from_millis(5)).await;
    fleet.tick().await;
    fake.set_status("aura-re36-aa", MachineStatus::Running);
    assert_eq!(fleet.poll().await, vec!["aa".to_string()]);
    assert_eq!(fleet.view("aa").expect("aa").state, VmState::Ready);
}

/// A meter reading of `cost_micro`, final when `complete`.
fn reading(cost_micro: i64, complete: bool) -> VmUsage {
    VmUsage {
        cost_micro,
        complete,
        ..VmUsage::default()
    }
}

#[tokio::test]
async fn destroying_records_the_last_reading_then_the_final_one() {
    let (fleet, fake, ledger) = fleet(Duration::from_secs(300));
    let view = fleet
        .provision(request("aa", MachineOrigin::Fresh))
        .await
        .expect("aa");
    fake.set_usage("aura-re36-aa", reading(410_000, false));
    fleet.record_usage().await;
    assert_eq!(
        fleet
            .view("aa")
            .and_then(|v| v.usage)
            .map(|u| u.usage.cost_micro),
        Some(410_000)
    );
    let id = fleet
        .destroy("aa", "archived")
        .await
        .expect("destroy")
        .expect("had one");
    assert!(fake.machine("aura-re36-aa").is_none());
    fake.set_usage("aura-re36-aa", reading(450_000, true));
    fleet
        .settle_usage(
            &id,
            &view.machine.name,
            &view.ledger,
            2,
            Duration::from_millis(1),
        )
        .await;
    let rows = ledger.rows();
    let last = &rows.last().expect("rows").1;
    assert_eq!(last.event, VmEvent::Usage);
    assert_eq!(
        last.usage.map(|u| (u.cost_micro, u.complete)),
        Some((450_000, true))
    );
    assert!(ledger.events(&view.ledger).contains(&VmEvent::Destroyed));
}

#[tokio::test]
async fn usage_refused_for_a_member_key_falls_back_quietly() {
    let (fleet, fake, ledger) = fleet(Duration::from_secs(300));
    fleet
        .provision(request("aa", MachineOrigin::Fresh))
        .await
        .expect("aa");
    fake.deny_usage();
    fleet.record_usage().await;
    assert!(fleet.usage_denied());
    assert!(!ledger
        .events("0://cloud/vm/terminal/aa")
        .contains(&VmEvent::Usage));
}

#[tokio::test]
async fn orphans_are_swept_and_kept_agents_are_not() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    fleet
        .provision(request("aa", MachineOrigin::Fresh))
        .await
        .expect("aa");
    fleet
        .provision(request("bb", MachineOrigin::Fresh))
        .await
        .expect("bb");
    let keep: HashSet<String> = ["aa".to_string()].into_iter().collect();
    let destroyed = fleet.sweep_orphans(&keep).await.expect("sweep");
    assert_eq!(destroyed, vec!["aura-re36-bb".to_string()]);
    assert!(fake.machine("aura-re36-aa").is_some());
}

#[tokio::test]
async fn the_orphan_sweep_never_takes_the_hubs_own_machine() {
    use crate::names::{LABEL_ROLE, ROLE_HUB};
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    let mut hub = crate::provider::NewMachine::named("aura-hub-1");
    hub.labels
        .insert(LABEL_INSTALL.into(), fleet.install().into());
    hub.labels.insert(LABEL_ROLE.into(), ROLE_HUB.into());
    fake.create(&hub, &MachineOrigin::Fresh).await.expect("hub");
    fleet
        .provision(request("bb", MachineOrigin::Fresh))
        .await
        .expect("bb");
    let destroyed = fleet.sweep_orphans(&HashSet::new()).await.expect("sweep");
    assert_eq!(destroyed, vec!["aura-re36-bb".to_string()]);
    assert!(fake.machine("aura-hub-1").is_some());
    assert!(fake.calls_matching("Destroy(aura-hub-1").is_empty());
}

#[tokio::test]
async fn forks_copy_the_parent_and_seal_its_agents() {
    let (fleet, fake, ledger) = fleet(Duration::from_secs(300));
    fleet
        .provision(request("aa", MachineOrigin::Fresh))
        .await
        .expect("aa");
    let mut child = request("bb", MachineOrigin::Fork("aura-re36-aa".into()));
    child.seal = vec!["aa".into()];
    let view = fleet.provision(child).await.expect("fork");
    assert_eq!(
        view.machine.source,
        Some(VmSource::Fork {
            parent: "aura-re36-aa".into()
        })
    );
    assert_eq!(
        ledger.events("0://cloud/vm/terminal/bb")[0],
        VmEvent::Forked
    );
    assert!(fake
        .calls()
        .iter()
        .any(|c| c.starts_with("Create(aura-re36-bb, Fork(")));
    // Each node gets its own token.
    assert_ne!(
        fleet.node_token("aa").map(|t| t.expose().to_string()),
        fleet.node_token("bb").map(|t| t.expose().to_string())
    );
}

#[tokio::test]
async fn an_adopted_machine_is_claimed_again_on_first_use() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    fleet
        .provision(request("aa", MachineOrigin::Fresh))
        .await
        .expect("aa");
    // A new hub process: a new fleet over the same provider.
    let ledger = Arc::new(MemoryLedger::default());
    let restarted = Arc::new(VmFleet::new(
        Arc::new(fake.clone()),
        ledger,
        settings(Duration::from_secs(300)),
    ));
    restarted
        .adopt(
            "aa",
            "0://terminal/aa",
            "p1",
            "aura-re36-aa",
            ("", Vec::new()),
            None,
        )
        .await
        .expect("adopt");
    assert!(restarted.node_token("aa").is_none());
    restarted.ensure_awake("aa").await.expect("claim");
    assert!(restarted.node_token("aa").is_some());
    restarted.check_node_protocol("aa").expect("current");
    assert_eq!(
        fake.calls_matching("SetAutoSuspend(").len(),
        2,
        "a machine taken back gets its idle settings again on its first claim"
    );
    restarted.claim("aa", &[]).await.expect("claimed again");
    assert_eq!(
        fake.calls_matching("SetIdleIgnoreOutbound(").len(),
        2,
        "once per hub run"
    );
}

#[tokio::test]
async fn an_adopted_node_older_than_the_hub_is_claimed_but_flagged() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    fleet
        .provision(request("aa", MachineOrigin::Fresh))
        .await
        .expect("aa");
    fake.on_exec(Arc::new(|_, _, stdin| claimed_by_an_older_node(stdin)));
    let restarted = Arc::new(VmFleet::new(
        Arc::new(fake.clone()),
        Arc::new(MemoryLedger::default()),
        settings(Duration::from_secs(300)),
    ));
    restarted
        .adopt(
            "aa",
            "0://terminal/aa",
            "p1",
            "aura-re36-aa",
            ("", Vec::new()),
            None,
        )
        .await
        .expect("adopt");

    restarted
        .ensure_awake("aa")
        .await
        .expect("claimed, so its agent can be brought back");
    assert!(restarted.node_token("aa").is_some());
    let err = restarted
        .check_node_protocol("aa")
        .expect_err("too old for new work");
    assert!(
        matches!(err, CloudError::OutdatedNode { has: 0, .. }),
        "{err:?}"
    );
}

/// Give the fake a managed source as it would appear in account inventory.
async fn archive_source(fake: &FakeProvider, name: &str, generation: &str) {
    let mut spec = crate::provider::NewMachine::named(name);
    spec.labels = [
        (LABEL_INSTALL, "inst-1"),
        (LABEL_AGENT, "aa"),
        (LABEL_OWNER, ALICE),
        (crate::names::LABEL_ROLE, crate::names::ROLE_AGENT),
        ("aura.generation", generation),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), v.into()))
    .collect();
    fake.create(&spec, &MachineOrigin::Fresh).await.unwrap();
}

#[tokio::test]
async fn archive_after_restart_requires_positive_ack_for_the_verified_generation() {
    let (fleet, fake, _) = fleet(Duration::ZERO);
    let generation = "a".repeat(64);
    let name = "aura-vm-original";
    let source = crate::fleet::ArchiveSource {
        agent: "aa",
        generation: &generation,
        name,
        owner_tag: ALICE,
    };
    archive_source(&fake, name, &generation).await;
    archive_source(&fake, "aura-vm-other", &"b".repeat(64)).await;
    assert!(fleet.view("aa").is_none());
    assert!(fleet
        .end_archive(&crate::fleet::ArchiveSource {
            generation: &"c".repeat(64),
            ..source
        })
        .await
        .is_err());
    fleet.end_archive(&source).await.unwrap();
    assert!(fake.machine(name).is_none());
    assert!(fake.machine("aura-vm-other").is_some());
    assert!(fleet.end_archive(&source).await.is_err());
    assert!(fake.calls_matching("Destroy(").is_empty());
}

#[tokio::test]
async fn archive_keeps_the_view_until_ack_and_records_its_usage() {
    let (fleet, fake, ledger) = fleet(Duration::ZERO);
    let generation = "a".repeat(64);
    let name = "aura-vm-original";
    let source = crate::fleet::ArchiveSource {
        agent: "aa",
        generation: &generation,
        name,
        owner_tag: ALICE,
    };
    archive_source(&fake, name, &generation).await;
    let view = fleet
        .adopt("aa", "0://terminal/aa", "p1", name, (ALICE, vec![]), None)
        .await
        .unwrap();
    fake.set_usage(name, reading(10, false));
    fleet.record_usage().await;
    let label =
        |g: &str| std::collections::BTreeMap::from([("aura.generation".to_owned(), g.to_owned())]);
    fake.set_labels(name, &label(&"b".repeat(64)))
        .await
        .unwrap();
    assert!(fleet.end_archive(&source).await.is_err());
    assert!(fleet.view("aa").is_some());
    assert!(!ledger.events(&view.ledger).contains(&VmEvent::Destroyed));
    fake.set_labels(name, &label(&generation)).await.unwrap();
    fake.set_usage(name, reading(20, true));
    fleet.end_archive(&source).await.unwrap();
    assert!(fleet.view("aa").is_none());
    tokio::time::timeout(Duration::from_secs(2), async {
        while !ledger
            .rows()
            .iter()
            .any(|(_, row)| row.reason.as_deref() == Some("final"))
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("final usage settled");
    let rows = ledger.rows();
    let costs: Vec<_> = rows
        .iter()
        .filter_map(|(_, row)| row.usage.map(|u| (row.event, u.cost_micro)))
        .collect();
    assert!(costs.ends_with(&[(VmEvent::Destroyed, 10), (VmEvent::Usage, 20)]));
    assert!(fake.calls_matching("Destroy(").is_empty());
}
