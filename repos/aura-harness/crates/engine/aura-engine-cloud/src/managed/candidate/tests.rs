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
    calls: UnboundedReceiver<(String, Value)>,
}

impl Stub {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (send, calls) = unbounded_channel();
        let (replies, answers) = unbounded_channel::<Value>();
        let answers = Arc::new(Mutex::new(answers));
        let app = Router::new().route(
            "/v1/cloud/fleet/runner/managed",
            post(
                move |headers: HeaderMap, Json(body): Json<Value>| async move {
                    send.send((headers["authorization"].to_str().unwrap().to_owned(), body))
                        .unwrap();
                    let result = answers.lock().await.try_recv().unwrap();
                    Json(result)
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let provider = Arc::new(runner_fixture(&dir, &origin));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            _dir: dir,
            provider,
            replies,
            calls,
        }
    }

    async fn open(&self, lease: Option<&LeaseRecord>) -> CloudResult<ManagedCandidate> {
        ManagedCandidate::open(&self.provider, "test", "o/r", 12, "main", lease).await
    }

    fn next(&mut self, action: &str, epoch: Option<u64>, body: Option<Value>) -> String {
        let (auth, request) = self.calls.try_recv().unwrap();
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
async fn only_a_verified_stage_enables_the_successor_epoch() {
    let mut api = Stub::new().await;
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
async fn probe_is_read_only_and_requires_the_exact_live_record() {
    let mut api = Stub::new().await;
    let record = lease();
    let mut changed = record.clone();
    changed.expires_at += chrono::Duration::seconds(5);
    api.replies.send(reply(Some(&changed), page())).unwrap();
    assert!(api.open(Some(&record)).await.is_err());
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
    let mut api = Stub::new().await;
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
    let mut api = Stub::new().await;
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
    let api = Stub::new().await;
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
    let api = Stub::new().await;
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

async fn refusal(provider: &ManagedProvider, status: u16, body: &str) -> CloudError {
    let response = axum::http::Response::builder()
        .status(status)
        .body(body.to_owned())
        .unwrap();
    let error = provider.candidate_refusal(response.into()).await;
    assert!(!format!("{error} {error:?}").contains("PRIVATE"));
    error
}

#[tokio::test]
async fn runner_refusals_only_show_known_status_code_pairs() {
    let dir = tempfile::tempdir().unwrap();
    let provider = crate::managed::tests::provider(&dir);
    for (status, code) in [
        (403, "FLEET_REFUSED"),
        (401, "UNAUTHORIZED"),
        (401, "FRESH_SIGN_IN_REQUIRED"),
        (503, "AUTH_UNAVAILABLE"),
        (503, "CLOUD_HUBS_UNAVAILABLE"),
        (503, "HUB_RELEASE_UNAVAILABLE"),
        (503, "DATABASE_UNAVAILABLE"),
        (500, "DATABASE_ERROR"),
    ] {
        let body = json!({"error":{"code":code,"message":"Bearer PRIVATE","phase":"PRIVATE","next":"PRIVATE","details":{"token":"PRIVATE"}}}).to_string();
        let error = refusal(&provider, status, &body).await;
        if code == "FRESH_SIGN_IN_REQUIRED" {
            assert!(matches!(
                error,
                CloudError::FreshSignInRequired("candidate")
            ));
        } else {
            assert!(error.to_string().contains(code), "{error}");
        }
        let wrong_status = if status == 403 { 401 } else { 403 };
        let error = refusal(&provider, wrong_status, &body).await;
        assert!(matches!(
            error,
            CloudError::Auth(_) | CloudError::FleetDenied("candidate")
        ));
        assert!(!error.to_string().contains(code));
    }
}

#[tokio::test]
async fn malformed_and_unknown_runner_refusals_keep_generic_errors() {
    let dir = tempfile::tempdir().unwrap();
    let provider = crate::managed::tests::provider(&dir);
    for body in [
        "PRIVATE",
        r#"{"error":{"code":"FLEET_REFUSED"}"#,
        r#"{"error":{"code":"PRIVATE","message":"FLEET_REFUSED"}}"#,
        r#"{"error":{"code":["FLEET_REFUSED"]}}"#,
        r#"{"error":{"code":"PRIVATE","code":"FLEET_REFUSED"}}"#,
        r#"{"error":{"code":"VM_OCCUPIED","message":"PRIVATE"}}"#,
        &json!({"error":{"code":"FLEET_REFUSED","message":"PRIVATE".repeat(600)}}).to_string(),
    ] {
        assert!(matches!(
            refusal(&provider, 403, body).await,
            CloudError::FleetDenied("candidate")
        ));
        assert!(matches!(
            refusal(&provider, 401, body).await,
            CloudError::Auth(_)
        ));
        assert_eq!(
            refusal(&provider, 503, body).await.to_string(),
            refused().to_string()
        );
    }
}
