//! A checkpoint tick must leave the channel hub usable, including when
//! the cloud is connected but a channel member still runs locally.

use super::*;
use crate::event_loop::checkpoints::attach_cloud;
use crate::event_loop::subagents::tests::fixture;
use aura_engine_cloud::hub::CloudHub;
use aura_engine_cloud::snapshots::AuraBinary;
use aura_engine_cloud::FakeProvider;

#[test]
fn collecting_sleep_checkpoints_does_not_lock_out_channel_messages() {
    let (done, finished) = std::sync::mpsc::channel();
    // A separate OS thread lets this deadline catch a synchronous mutex
    // deadlock, which a timeout on the same async runtime cannot interrupt.
    let worker = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let fixture = fixture("unused");
            let cloud_dir = tempfile::tempdir().unwrap();
            let cloud = CloudHub::new(
                aura_config::CloudConfig::defaults(),
                fixture.records.clone(),
                cloud_dir.path().to_path_buf(),
                Arc::new(FakeProvider::new()),
                AuraBinary::Installed,
            )
            .unwrap();
            attach_cloud(&fixture.hub, &cloud);
            let member = AgentId::new([7; 32]);
            lock(&fixture.hub.channel_members).insert(member);
            let service = Service {
                hub: Arc::clone(&fixture.hub),
                limit: Arc::new(Semaphore::new(AT_ONCE)),
                pending: Mutex::new(HashMap::new()),
            };
            service.collect_sleep_checkpoints().await;
            assert!(fixture
                .hub
                .channel_members
                .try_lock()
                .unwrap()
                .contains(&member));
        });
        done.send(()).unwrap();
    });
    finished
        .recv_timeout(Duration::from_secs(30))
        .expect("checkpoint collection must finish without blocking channel messages");
    worker.join().unwrap();
}
