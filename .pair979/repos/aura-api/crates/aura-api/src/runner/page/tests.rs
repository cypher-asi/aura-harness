use super::*;
use crate::{
    auth::ZosUserId,
    cloud_hubs::{Vm, VmStatus},
    runner::Relay,
};
use aura_db::Tenant;
use chrono::TimeDelta;
use serde_json::json;
use std::sync::{
    atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering::SeqCst},
    Arc,
};
use tokio::sync::{Mutex, MutexGuard, Notify};

fn selection() -> Binding {
    let hash = blake3::hash(b"aura-repo:org/repo").to_hex();
    let name = format!("aura-queue-{}", &hash[..8]);
    Binding {
        user: ZosUserId::new("6f1c0d5e-0000-4000-8000-000000000001").unwrap(),
        session: "active".into(),
        tenant: Tenant {
            user_id: "00000000-0000-0000-0000-000000000001".parse().unwrap(),
            org_id: "00000000-0000-0000-0000-000000000002".parse().unwrap(),
        },
        queue: Queue {
            name: name.clone(),
            repository: "Org/Repo".into(),
            repository_id: 42,
            target: "main".into(),
        },
        machine: Vm {
            name,
            status: VmStatus::Running,
            isolated: true,
            shared: false,
            region: "test".into(),
            domain: "unused.invalid".into(),
            labels: Default::default(),
        },
    }
}

fn records() -> Records {
    let binding = selection();
    let queue = binding.queue.clone();
    let incumbent = Incarnation {
        instance_id: "vm-1".into(),
        process_id: "start-1".into(),
    };
    let lease = Lease {
        owner: format!("runner:{}", queue.name),
        epoch: 4,
        expires_at: DateTime::from_timestamp_millis(90000).unwrap(),
    };
    Records {
        revision: 1,
        assignments: vec![Assignment {
            binding,
            incumbent: incumbent.clone(),
            session_active: true,
        }],
        processes: vec![Process {
            peer: incumbent,
            running: true,
            drained: false,
            queue: queue.clone(),
            lease: lease.clone(),
        }],
        git: vec![Git { queue, lease }],
    }
}

struct Fixture {
    state: Mutex<Records>,
    now: AtomicI64,
    lost: AtomicBool,
    reads: AtomicUsize,
    resume: Notify,
}
struct Locked<'a>(&'a Fixture, MutexGuard<'a, Records>);

#[async_trait::async_trait]
impl Source for Arc<Fixture> {
    async fn acquire(&self, slot: &str) -> Option<Box<dyn Fence + '_>> {
        assert_eq!(slot, selection().queue.name);
        Some(Box::new(Locked(self, self.state.lock().await)))
    }
}

#[async_trait::async_trait]
impl Fence for Locked<'_> {
    fn records(&self) -> Option<&Records> {
        (!self.0.lost.load(SeqCst)).then_some(&self.1)
    }
    fn now(&self) -> Option<DateTime<Utc>> {
        DateTime::from_timestamp_millis(self.0.now.load(SeqCst))
    }
    async fn page(&mut self, finished: usize, deadline: DateTime<Utc>) -> Option<Value> {
        assert_eq!(deadline.timestamp_millis(), 60000);
        self.0.reads.fetch_add(1, SeqCst);
        self.0.resume.notified().await;
        Some(
            json!({"owner":self.1.git[0].lease.owner,"repository_id":42,"drained":false,"entries":[],"older":finished,"held":null}),
        )
    }
}

fn setup() -> (Relay, Arc<Fixture>) {
    let fixture = Arc::new(Fixture {
        state: Mutex::new(records()),
        now: 0.into(),
        lost: false.into(),
        reads: 0.into(),
        resume: Notify::new(),
    });
    let clock = fixture.clone();
    (
        Relay::new(
            Arc::new(PageAuthority(fixture.clone())),
            Arc::new(move || clock.now.load(SeqCst)),
        ),
        fixture,
    )
}

const PAGE: Command = Command::Page { finished: 7 };

#[tokio::test]
async fn independent_proofs_required_at_issue_and_dispatch() {
    let mutations: &[fn(&mut Records)] = &[
        |r| r.assignments.clear(),
        |r| r.processes.clear(),
        |r| r.git.clear(),
        |r| r.processes.extend(records().processes),
        |r| r.assignments.extend(records().assignments),
        |r| r.git.extend(records().git),
        |r| r.assignments[0].session_active = false,
        |r| r.assignments[0].binding.session.push('x'),
        |r| r.assignments[0].binding.tenant.user_id = Default::default(),
        |r| r.assignments[0].incumbent.instance_id.push('x'),
        |r| r.processes[0].peer.process_id.push('x'),
        |r| r.processes[0].running = false,
        |r| r.processes[0].drained = true,
        |r| r.processes[0].queue.repository_id += 1,
        |r| r.processes[0].queue.target.push('x'),
        |r| r.git[0].queue.repository.push('x'),
        |r| r.git[0].queue.target.push('x'),
        |r| r.git[0].lease.owner.push('x'),
        |r| r.git[0].lease.epoch += 1,
        |r| r.git[0].lease.expires_at += TimeDelta::milliseconds(1),
        |r| {
            r.git[0].lease.epoch = 0;
            r.processes[0].lease = r.git[0].lease.clone();
        },
        |r| {
            r.git[0].lease.owner.push('x');
            r.processes[0].lease = r.git[0].lease.clone();
        },
    ];
    let (relay, f) = setup();
    let b = selection();
    let (_, token) = relay.issue(&b).await.unwrap();
    f.resume.notify_one();
    for mutate in mutations {
        let mut next = records();
        mutate(&mut next);
        *f.state.lock().await = next;
        assert!(relay.issue(&b).await.is_none());
        assert!(relay.dispatch(&token, &b, PAGE).await.is_none());
    }
    assert_eq!(f.reads.load(SeqCst), 0);
}

#[tokio::test]
async fn replacement_or_same_epoch_renewal_invalidates_bearer() {
    let (relay, f) = setup();
    let b = selection();
    let (_, token) = relay.issue(&b).await.unwrap();
    f.resume.notify_one();
    for replace in [true, false] {
        let mut r = records();
        if replace {
            r.assignments[0].incumbent.process_id.push('2');
            r.processes[0].peer = r.assignments[0].incumbent.clone();
        } else {
            r.git[0].lease.expires_at += TimeDelta::milliseconds(1);
            r.processes[0].lease = r.git[0].lease.clone();
        }
        *f.state.lock().await = r;
        assert!(relay.issue(&b).await.is_some());
        assert!(relay.dispatch(&token, &b, PAGE).await.is_none());
    }
    assert_eq!(f.reads.load(SeqCst), 0);
}

#[tokio::test]
async fn only_pages_reach_reader() {
    let (relay, f) = setup();
    let b = selection();
    let (_, token) = relay.issue(&b).await.unwrap();
    f.resume.notify_one();
    for command in [
        Command::Log(serde_json::from_value(json!({"id":"x"})).unwrap()),
        Command::Act(
            serde_json::from_value(json!({"action":{"action":"resume"},"by":"x"})).unwrap(),
        ),
        Command::Enqueue(
            serde_json::from_value(json!({"push":{"branch":"x","head":"x"},"origin":{}})).unwrap(),
        ),
    ] {
        assert!(relay.dispatch(&token, &b, command).await.is_none());
    }
    assert_eq!(f.reads.load(SeqCst), 0);
    f.now.store(90000, SeqCst);
    assert!(relay.issue(&b).await.is_none());
}

#[tokio::test]
async fn read_excludes_stop_and_revocation_until_commit() {
    let (relay, f) = setup();
    let b = selection();
    let (_, token) = relay.issue(&b).await.unwrap();
    let mut read = Box::pin(relay.dispatch(&token, &b, PAGE));
    tokio::select! {biased; _=&mut read=>panic!(), _=std::future::ready(())=>{}}
    assert_eq!(f.reads.load(SeqCst), 1);
    assert!(f.state.try_lock().is_err());
    let mut revoke = Box::pin(relay.revoke(&token));
    tokio::select! {biased; _=&mut revoke=>panic!(), _=std::future::ready(())=>{}}
    f.resume.notify_one();
    assert_eq!(read.await.unwrap()["older"], 7);
    revoke.await;
    assert!(relay.dispatch(&token, &b, PAGE).await.is_none());
    assert!(f.state.try_lock().is_ok());
}

#[tokio::test]
async fn cancellation_deadline_or_fence_loss_during_read() {
    for outcome in ["cancel", "deadline", "lost"] {
        let (relay, f) = setup();
        let b = selection();
        let (_, token) = relay.issue(&b).await.unwrap();
        let mut read = Box::pin(relay.dispatch(&token, &b, PAGE));
        tokio::select! {biased; _=&mut read=>panic!(), _=std::future::ready(())=>{}}
        assert_eq!(f.reads.load(SeqCst), 1);
        if outcome == "cancel" {
            drop(read);
        } else {
            if outcome == "lost" {
                f.lost.store(true, SeqCst);
            } else {
                f.now.store(60000, SeqCst);
            }
            f.resume.notify_one();
            assert!(read.await.is_none());
        }
        assert!(f.state.try_lock().is_ok());
        relay.revoke(&token).await;
    }
}
mod races;
