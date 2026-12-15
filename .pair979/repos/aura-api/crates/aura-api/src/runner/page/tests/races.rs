use super::*;
use local::{start, Controller, Endpoint, State};

#[derive(Default)]
struct Gate {
    calls: AtomicUsize,
    resume: Notify,
}
struct Peer(Arc<Gate>);

#[async_trait::async_trait]
impl Endpoint for Peer {
    async fn page(&self, finished: usize, deadline: DateTime<Utc>) -> Option<Value> {
        self.0.calls.fetch_add(1, SeqCst);
        assert_eq!(deadline.timestamp_millis(), 60000);
        self.0.resume.notified().await;
        Some(
            json!({"owner":records().processes[0].lease.owner,"repository_id":42,"drained":false,"older":finished}),
        )
    }
}

fn state(gate: Arc<Gate>) -> State {
    let records = records();
    let (registration, peer) = start(records.processes[0].peer.clone(), Peer(gate));
    State {
        records,
        registration,
        peer,
    }
}

fn setup_local() -> (Controller, Relay, Arc<Gate>) {
    let gate = Arc::new(Gate::default());
    let (controller, reader) = Controller::open(state(gate.clone()), Arc::new(|| 0));
    let relay = Relay::new(Arc::new(PageAuthority(reader)), Arc::new(|| 0));
    (controller, relay, gate)
}

#[tokio::test]
async fn writers_wait_and_reverted_changes_never_revive_grants() {
    let changes: &[fn(&mut State)] = &[
        |s| *s = state(Arc::default()), // restart, identical labels
        |s| s.records.processes[0].drained = true,
        |s| s.records.processes[0].running = false,
        |s| s.records.assignments[0].session_active = false,
        |s| s.records.assignments.clear(),
        |s| s.peer = state(Arc::default()).peer,
        |s| {
            s.records.git[0].lease.expires_at += TimeDelta::milliseconds(1);
            s.records.processes[0].lease = s.records.git[0].lease.clone();
        },
    ];
    for change in changes {
        let (controller, relay, gate) = setup_local();
        let binding = selection();
        let (_, token) = relay.issue(&binding).await.unwrap();
        let mut read = Box::pin(relay.dispatch(&token, &binding, PAGE));
        tokio::select! {biased; _=&mut read=>panic!(), _=std::future::ready(())=>{}}
        assert_eq!(gate.calls.load(SeqCst), 1);
        assert!(relay.issue(&binding).await.is_none());
        let mut writer = Box::pin(controller.change(change));
        tokio::select! {biased; _=&mut writer=>panic!(), _=std::future::ready(())=>{}}
        gate.resume.notify_one();
        assert_eq!(read.await.unwrap()["older"], 7);
        writer.await.unwrap();
        assert!(relay.dispatch(&token, &binding, PAGE).await.is_none());
        controller
            .change(|s| *s = state(gate.clone()))
            .await
            .unwrap();
        assert!(relay.issue(&binding).await.is_some());
        gate.resume.notify_one();
        assert!(relay.dispatch(&token, &binding, PAGE).await.is_none());
        assert_eq!(gate.calls.load(SeqCst), 1);
    }
}

#[tokio::test]
async fn cancellation_releases_writer_and_unregistered_peer_cannot_read() {
    let (controller, relay, gate) = setup_local();
    let binding = selection();
    let (_, token) = relay.issue(&binding).await.unwrap();
    let mut read = Box::pin(relay.dispatch(&token, &binding, PAGE));
    tokio::select! {biased; _=&mut read=>panic!(), _=std::future::ready(())=>{}}
    assert_eq!(gate.calls.load(SeqCst), 1);
    let impostor = Arc::new(Gate::default());
    let mut writer = Box::pin(controller.change(|s| s.peer = state(impostor.clone()).peer));
    tokio::select! {biased; _=&mut writer=>panic!(), _=std::future::ready(())=>{}}
    drop(read);
    writer.await.unwrap();
    assert!(relay.issue(&binding).await.is_none());
    assert!(relay.dispatch(&token, &binding, PAGE).await.is_none());
    assert_eq!(impostor.calls.load(SeqCst), 0);
}
