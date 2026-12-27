use super::*;
use crate::managed::{runner_fixture, tests::sign_in};
use aura_exec_merge_queue::runner::RunnerApi;
use aura_exec_merge_queue::{EntryId, MergeRequest, MergeStatus, QueueAction, QueuedPush};
use axum::{http::HeaderMap, routing::post, Json, Router};
use serde_json::json;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

fn name() -> String {
    format!("{}-abcd0123", runner_name("o/r"))
}

fn lease() -> LeaseRecord {
    LeaseRecord {
        owner: format!("runner:{}", name()),
        epoch: 8,
        expires_at: Utc::now() + chrono::Duration::minutes(5),
    }
}

fn page() -> Value {
    json!({"entries":[], "older":0, "owner":lease().owner, "repository_id":12})
}

fn reply(record: Option<&LeaseRecord>, result: Value) -> Value {
    let mut reply = json!({
        "name":name(), "instance_id":"vm-1", "process_id":"a".repeat(64), "build":"b1",
        "identity_id":"test", "tenant_user_id":"account-1", "repository":"o/r",
        "repository_id":12, "target":"main", "lease":record
    });
    reply["result"] = result;
    reply
}

struct Stub {
    _dir: tempfile::TempDir,
    provider: Arc<ManagedProvider>,
    replies: UnboundedSender<Value>,
    calls: UnboundedReceiver<(String, Value, String)>,
}

impl Stub {
    fn new() -> Self {
        Self::with_authority(false)
    }

    fn with_authority(granted: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (send, calls) = unbounded_channel();
        let (replies, answers) = unbounded_channel::<Value>();
        let answers = Arc::new(Mutex::new(answers));
        let app = Router::new().route(
            if granted {
                "/v1/hub/cloud/runner"
            } else {
                "/v1/cloud/fleet/runner/managed"
            },
            post(
                move |headers: HeaderMap, Json(body): Json<Value>| async move {
                    send.send((
                        headers["authorization"].to_str().unwrap().to_owned(),
                        body,
                        headers["x-aura-runner-trace"].to_str().unwrap().to_owned(),
                    ))
                    .unwrap();
                    let result = answers.lock().await.try_recv().unwrap();
                    let status = if result == json!(403) {
                        axum::http::StatusCode::FORBIDDEN
                    } else {
                        axum::http::StatusCode::OK
                    };
                    (status, Json(result))
                },
            ),
        );
        let origin = crate::managed::fixture::serve(app);
        let provider = Arc::new(if granted {
            crate::managed::tests::provider(&dir)
                .with_grant(Arc::new(Grant(origin)))
                .unwrap()
        } else {
            runner_fixture(&dir, &origin)
        });
        Self {
            _dir: dir,
            provider,
            replies,
            calls,
        }
    }

    async fn open(&self, lease: Option<&LeaseRecord>) -> CloudResult<ManagedCandidate> {
        ManagedCandidate::open(
            &self.provider,
            &Owner::from_subject("test").unwrap(),
            "o/r",
            12,
            "main",
            lease,
        )
        .await
    }

    fn next(&mut self, action: &str, epoch: Option<u64>, body: Option<Value>) -> String {
        let (auth, request, _) = self.calls.try_recv().unwrap();
        let mut expected =
            json!({"action":action,"repository":"o/r","repository_id":12,"target":"main"});
        if let Some(epoch) = epoch {
            expected["instance_id"] = json!("vm-1");
            expected["process_id"] = json!("a".repeat(64));
            expected["epoch"] = json!(epoch);
        }
        if let Some(body) = body {
            expected["body"] = body;
        }
        assert_eq!(request, expected);
        auth
    }
}

fn journal() -> QueueState {
    let mut journal = QueueState::default();
    for branch in ["one", "done", "two"] {
        journal.enqueue(
            MergeRequest {
                push: QueuedPush {
                    branch: branch.into(),
                    head: format!("{branch}-head"),
                    remote: None,
                },
                origin: Default::default(),
            },
            Utc::now(),
        );
    }
    journal.entries[1].status = MergeStatus::Merged;
    journal.paused = Some(Paused {
        by: "owner".into(),
        reason: "wait".into(),
        since: Utc::now(),
    });
    journal
}

#[test]
fn ack_requires_exact_pending_order_status_head_and_manual_pause() {
    let journal = journal();
    let mut ack = RunnerPage {
        entries: journal.entries.clone(),
        paused: journal.paused.clone(),
        ..RunnerPage::default()
    };
    ack.entries.remove(1);
    ack.entries[0].id = EntryId::new("q99");
    assert!(acknowledges(&ack, &journal));
    ack.entries.reverse();
    assert!(!acknowledges(&ack, &journal));
    ack.entries.reverse();
    ack.entries[0].status = MergeStatus::Running;
    assert!(!acknowledges(&ack, &journal));
    ack.entries[0].status = MergeStatus::Queued;
    ack.paused.as_mut().unwrap().reason.clear();
    assert!(!acknowledges(&ack, &journal));
    ack.paused = journal.paused.clone();
    ack.entries[0].head.clear();
    assert!(!acknowledges(&ack, &journal));
}

#[tokio::test]
async fn rejected_stage_acknowledgements_use_the_stage_trace_without_secrets() {
    let mut api = Stub::new();
    api.replies.send(reply(None, Value::Null)).unwrap();
    let mut candidate = api.open(None).await.unwrap();
    api.next("prepare", None, None);
    let local = LeaseRecord {
        owner: "hub:host".into(),
        epoch: 7,
        ..lease()
    };
    let journal = journal();
    let mut mismatch = page();
    mismatch["paused"] = json!(journal.paused);
    mismatch["paused"]["reason"] = json!("PRIVATE-reason");
    for result in [json!("PRIVATE-malformed"), mismatch] {
        api.replies.send(reply(None, result)).unwrap();
        let message = candidate
            .stage(&local, &journal)
            .await
            .unwrap_err()
            .to_string();
        let (_, request, trace) = api.calls.try_recv().unwrap();
        assert_eq!(request["action"], "stage");
        assert!(lower_hex(&trace, 32));
        assert!(message.contains("staging acknowledgement"));
        assert!(message.ends_with(&trace));
        assert!(!message.contains("PRIVATE"));
        assert!(!message.contains("fixture-zid"));
        assert!(candidate.page(0).await.is_err());
        assert!(api.calls.is_empty());
    }
}

#[tokio::test]
async fn only_a_verified_stage_enables_the_successor_epoch() {
    let mut api = Stub::new();
    api.replies.send(reply(None, Value::Null)).unwrap();
    let mut candidate = api.open(None).await.unwrap();
    assert_eq!(candidate.name, name());
    assert_eq!(api.next("prepare", None, None), "Bearer fixture-zid");
    assert!(candidate.page(0).await.is_err());
    let journal = journal();
    let mut local = LeaseRecord {
        owner: "hub:host".into(),
        epoch: u64::MAX,
        ..lease()
    };
    assert!(candidate.stage(&local, &journal).await.is_err());
    local.epoch = 7;
    let body = json!({"owner": local.owner, "next_seq":journal.next_seq,
        "entries": journal.entries, "paused":journal.paused});
    api.replies.send(reply(None, page())).unwrap();
    assert!(candidate.stage(&local, &journal).await.is_err());
    api.next("stage", Some(7), Some(body.clone()));
    assert!(candidate.page(0).await.is_err());
    assert!(api.calls.is_empty());
    let mut ack = page();
    ack["entries"] = json!([journal.entries[0], journal.entries[2]]);
    ack["paused"] = json!(journal.paused);
    sign_in(&api.provider, "renewed");
    api.replies.send(reply(None, ack)).unwrap();
    candidate.stage(&local, &journal).await.unwrap();
    assert_eq!(api.next("stage", Some(7), Some(body)), "Bearer renewed");
    assert!(candidate.stage(&local, &journal).await.is_err());
    let client: Arc<dyn RunnerApi> = Arc::new(candidate);
    api.replies.send(reply(Some(&lease()), page())).unwrap();
    client.page(17).await.unwrap();
    api.next("page", Some(8), Some(json!({"finished":17})));
    assert!(client.release().await.is_err());
    assert!(client.handoff(vec![]).await.is_err());
    assert!(client.restart().await.is_err());
    assert!(api.calls.is_empty());
}

#[tokio::test]
async fn probe_accepts_a_concurrent_renewal_without_changing_the_owner_or_epoch() {
    let mut api = Stub::new();
    let record = lease();
    let mut changed = record.clone();
    changed.expires_at += chrono::Duration::seconds(18);
    api.replies.send(reply(Some(&changed), page())).unwrap();
    api.open(Some(&record)).await.unwrap();
    api.next("probe", None, None);
    api.replies.send(reply(Some(&record), page())).unwrap();
    let mut candidate = api.open(Some(&record)).await.unwrap();
    api.next("probe", None, None);
    assert!(candidate.stage(&record, &journal()).await.is_err());
    assert!(api.calls.is_empty());
    api.replies.send(reply(Some(&record), page())).unwrap();
    assert!(candidate.release_if_drained().await.is_err());
    api.next("release-if-drained", Some(8), None);
    api.replies.send(reply(None, page())).unwrap();
    candidate.release_if_drained().await.unwrap();
    api.next("release-if-drained", Some(8), None);
}

#[tokio::test]
async fn failed_refresh_blocks_the_action_and_is_retried_before_it() {
    let mut api = Stub::new();
    let record = lease();
    api.replies.send(reply(Some(&record), page())).unwrap();
    let candidate = api.open(Some(&record)).await.unwrap();
    api.next("probe", None, None);
    *candidate.refresh_at.lock().await = Instant::now();
    api.replies.send(reply(Some(&record), Value::Null)).unwrap();
    let hold = Duration::from_secs(5);
    assert!(candidate.drain(hold).await.is_err());
    api.next("refresh", Some(8), None);
    assert!(api.calls.is_empty());
    api.replies.send(reply(Some(&record), page())).unwrap();
    api.replies.send(reply(Some(&record), json!(true))).unwrap();
    assert!(candidate.drain(hold).await.unwrap());
    api.next("refresh", Some(8), None);
    api.next("drain", Some(8), Some(json!({"hold_secs":5})));
    api.replies.send(reply(Some(&record), page())).unwrap();
    candidate.page(0).await.unwrap();
    api.next("page", Some(8), Some(json!({"finished":0})));
}

#[tokio::test]
async fn normal_actions_keep_their_regular_wire_bodies() {
    let mut api = Stub::new();
    let record = lease();
    api.replies.send(reply(Some(&record), page())).unwrap();
    let candidate = api.open(Some(&record)).await.unwrap();
    api.next("probe", None, None);
    let push = EnqueueRequest::from(MergeRequest {
        push: QueuedPush {
            branch: "new".into(),
            head: "tip".into(),
            remote: None,
        },
        origin: Default::default(),
    });
    api.replies
        .send(reply(Some(&record), json!({"id":"q5", "kind":"added"})))
        .unwrap();
    let added = candidate.enqueue(&push).await.unwrap();
    api.next("entries", Some(8), Some(json!(push)));
    let act = ActRequest {
        action: QueueAction::Resume,
        by: "owner".into(),
        entry: None,
    };
    api.replies
        .send(reply(
            Some(&record),
            json!({"Ok":{"said":"resumed","entry":null}}),
        ))
        .unwrap();
    assert!(candidate.act(&act).await.unwrap().is_ok());
    api.next("act", Some(8), Some(json!(act)));
    let query = LogQuery {
        id: added.id,
        entry: None,
        attempt: None,
        from: 0,
    };
    api.replies
        .send(reply(
            Some(&record),
            json!(aura_exec_merge_queue::LogChunk::default()),
        ))
        .unwrap();
    assert!(candidate.log(&query).await.unwrap().is_some());
    api.next("log", Some(8), Some(json!(query)));
}

#[tokio::test]
async fn incomplete_or_inconsistent_preparation_is_refused() {
    let api = Stub::new();
    let mut missing = reply(None, Value::Null);
    missing.as_object_mut().unwrap().remove("lease");
    api.replies.send(missing).unwrap();
    assert!(api.open(None).await.is_err());
    for (key, value) in [
        ("name", json!(runner_name("o/r"))),
        ("name", json!(format!("{}-ABCDEF00", runner_name("o/r")))),
        ("process_id", json!("A".repeat(64))),
        ("build", json!(" ")),
        ("instance_id", json!("")),
        ("identity_id", json!("other")),
        ("tenant_user_id", json!("")),
        ("repository_id", json!(13)),
        ("target", json!("dev")),
    ] {
        let mut bad = reply(None, Value::Null);
        bad[key] = value;
        api.replies.send(bad).unwrap();
        assert!(api.open(None).await.is_err(), "{key}");
    }
}

#[tokio::test]
async fn changed_pins_or_lease_are_refused() {
    let api = Stub::new();
    let record = lease();
    api.replies.send(reply(Some(&record), page())).unwrap();
    let candidate = api.open(Some(&record)).await.unwrap();
    for (path, value) in [
        ("/instance_id", json!("vm-2")),
        ("/process_id", json!("f".repeat(64))),
        ("/build", json!("b2")),
        ("/tenant_user_id", json!("account-2")),
        ("/lease/owner", json!("other")),
        ("/lease/epoch", json!(9)),
        ("/lease/expires_at", json!(Utc::now())),
        ("/result/owner", json!("other")),
        ("/result/repository_id", Value::Null),
    ] {
        let mut bad = reply(Some(&record), page());
        *bad.pointer_mut(path).unwrap() = value;
        api.replies.send(bad).unwrap();
        assert!(candidate.page(0).await.is_err(), "{path}");
    }
    let count = api.calls.len();
    api.provider.auth.vault().clear_zid_session().unwrap();
    assert!(candidate.page(0).await.is_err());
    assert_eq!(api.calls.len(), count);
}

mod diagnostics;

#[tokio::test]
async fn forbidden_stage_at_desktop_epoch_77_does_not_enable_cloud() {
    let mut api = Stub::new();
    api.replies.send(reply(None, Value::Null)).unwrap();
    let mut candidate = api.open(None).await.unwrap();
    api.next("prepare", None, None);
    let local = LeaseRecord {
        owner: "hub:session-a:same-checkout".into(),
        epoch: 77,
        ..lease()
    };
    api.replies.send(json!(403)).unwrap();
    assert!(candidate.stage(&local, &journal()).await.is_err());
    let (_, request, _) = api.calls.try_recv().unwrap();
    assert_eq!(request["action"], "stage");
    assert_eq!(request["epoch"], 77);
    assert!(candidate.page(0).await.is_err());
    assert!(api.calls.is_empty());
}

struct Grant(String);

#[async_trait::async_trait]
impl crate::AgentGrant for Grant {
    fn origin(&self) -> &str {
        &self.0
    }

    fn owner(&self) -> aura_core_auth::Owner {
        aura_core_auth::Owner::Zid {
            user_id: "test".into(),
        }
    }

    async fn request(
        &self,
        method: reqwest::Method,
        path: &str,
    ) -> CloudResult<reqwest::RequestBuilder> {
        assert_eq!(path, "/v1/hub/cloud/runner");
        assert_eq!(method, reqwest::Method::POST);
        Ok(reqwest::Client::new()
            .post(format!("{}{path}", self.0))
            .header("authorization", "DPoP fixture"))
    }
}

#[tokio::test]
async fn hub_without_desktop_follows_the_pinned_process_but_cannot_administer_it() {
    let mut api = Stub::with_authority(true);
    assert!(api.open(None).await.is_err());
    let record = lease();
    api.replies.send(reply(Some(&record), page())).unwrap();
    let peer = api.open(Some(&record)).await.unwrap();
    assert_eq!(api.next("probe", None, None), "DPoP fixture");
    *peer.refresh_at.lock().await = Instant::now();
    api.replies.send(reply(Some(&record), page())).unwrap();
    peer.page(3).await.unwrap();
    assert_eq!(
        api.next("page", Some(record.epoch), Some(json!({"finished":3}))),
        "DPoP fixture"
    );
    assert!(peer.release_if_drained().await.is_err());
    assert!(peer.drain(Duration::from_secs(30)).await.is_err());
    assert!(api.calls.is_empty());
}

#[tokio::test]
async fn a_renewal_cannot_change_the_owner_epoch_or_move_expiry_back() {
    let mut api = Stub::new();
    let before = lease();
    let mut renewed = before.clone();
    renewed.expires_at += chrono::Duration::seconds(18);
    for denied in [
        LeaseRecord {
            owner: "runner:other".into(),
            ..renewed.clone()
        },
        LeaseRecord {
            epoch: before.epoch + 1,
            ..renewed.clone()
        },
        LeaseRecord {
            expires_at: before.expires_at - chrono::Duration::seconds(1),
            ..renewed.clone()
        },
    ] {
        api.replies.send(reply(Some(&denied), page())).unwrap();
        assert!(api.open(Some(&before)).await.is_err());
        api.next("probe", None, None);
    }
    let expired = LeaseRecord {
        expires_at: Utc::now(),
        ..before
    };
    api.replies.send(reply(Some(&renewed), page())).unwrap();
    assert!(api.open(Some(&expired)).await.is_err());
    api.next("probe", None, None);
}
