//! Start request through first completed turn, not just VM creation.

use super::*;
use aura_core_protocol::cloud::NODE_PROTOCOL;
use aura_engine_cloud::snapshots::{binary_digest, CHECK_PROTOCOL};

async fn unplaced() -> Placed {
    let node_dir = tempfile::tempdir().expect("node");
    let node = TestNode::serve(node_dir.path(), "done").await;
    let hub_dir = tempfile::tempdir().expect("hub");
    let binary = hub_dir.path().join("aura-linux");
    std::fs::write(&binary, b"snapshot binary").expect("snapshot build");
    let fake = FakeProvider::new();
    fake.set_node_domain(node.base.clone());
    let exec = node.exec_handler();
    let installed = binary.clone();
    fake.on_exec(Arc::new(move |machine, command, stdin| {
        let mut output = exec(machine, command, stdin);
        if command == CHECK_PROTOCOL {
            output.stdout = NODE_PROTOCOL.to_string().into_bytes();
        } else if command.contains("node claim") {
            let mut answer: serde_json::Value =
                serde_json::from_slice(&output.stdout).expect("claim");
            answer["build"] = binary_digest(&installed).expect("digest").into();
            output.stdout = serde_json::to_vec(&answer).expect("json");
        }
        output
    }));
    let hub = CloudHub::new(
        CloudConfig::defaults(),
        Arc::new(RocksStore::open(hub_dir.path().join("db"), false).expect("open")),
        hub_dir.path().join("cloud"),
        Arc::new(fake.clone()),
        AuraBinary::Upload(binary.clone()),
    )
    .expect("hub");
    let p = Placed {
        hub,
        fake,
        node,
        agent: AgentId::new([6; 32]),
        hub_dir,
        node_dir,
    };
    repo(&p.request().project_dir, "fixture\n");
    hooks::cache_snapshot(&p.hub, &p.request())
        .await
        .expect("cache");
    std::fs::write(binary, b"compatible cached binary").expect("current build");
    hooks::hold_refresh(&p.hub);
    p
}

#[tokio::test]
async fn request_through_first_turn_during_refresh() {
    let p = unplaced().await;
    let request = p.request();
    let (boot, mut shown) = BootReporter::channel();
    let began = std::time::Instant::now();
    tokio::time::timeout(Duration::from_secs(60), async {
        p.hub.place(request, &boot).await.expect("place");
        let ask = crate::cloud::hub::TurnAsk {
            prompt: "say done".into(),
            model: Some("mock-model".into()),
            ..Default::default()
        };
        let mut events = p.hub.run_turn(p.agent, ask, CancellationToken::new());
        while let Some(event) = events.recv().await {
            match event {
                RemoteEvent::Done(_) => return,
                RemoteEvent::Failed(err) => panic!("turn failed: {err}"),
                _ => {}
            }
        }
        panic!("no completed turn");
    })
    .await
    .expect("start must not wait for refresh");
    eprintln!(
        "simulated start request through first Done: {:?}",
        began.elapsed()
    );
    assert!(hooks::refreshing(&p.hub));
    let digest = binary_digest(&p.hub_dir.path().join("aura-linux")).expect("digest");
    let mut installed = false;
    while let Ok(event) = shown.try_recv() {
        if let aura_engine_cloud::BootEvent::Log { line, .. } = event {
            installed |= line.contains(&digest) && line.contains("before its first claim");
        }
    }
    assert!(installed, "the cached build was selected before claim");
}
