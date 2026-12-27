use super::*;
use crate::cloud_hubs::{fake::FakeBoxd, CloudBuildSource, MemoryMakings};
use crate::github::fake::FakeGithub;
use std::sync::Arc;

#[test]
fn trace_accepts_only_one_lowercase_hex_id() {
    let mut headers = HeaderMap::new();
    let key = "x-aura-runner-trace";
    assert_eq!(trace(&headers), None);
    for invalid in [
        "private input",
        &"a".repeat(31),
        &"a".repeat(33),
        &"A".repeat(32),
        &"g".repeat(32),
    ] {
        headers.insert(key, invalid.parse().unwrap());
        assert_eq!(trace(&headers), None);
    }
    let valid = "0123456789abcdef0123456789abcdef";
    headers.insert(key, valid.parse().unwrap());
    assert_eq!(trace(&headers), Some(valid));
    headers.append(key, valid.parse().unwrap());
    assert_eq!(trace(&headers), None);
}

fn request() -> Request {
    serde_json::from_value(json!({"action":"prepare","repository":"acme/app",
        "repository_id":11,"target":"main"}))
    .unwrap()
}

fn name() -> String {
    let tag = blake3::hash(b"aura-repo:acme/app").to_hex();
    format!("aura-queue-{}-c0ffee00", &tag[..8])
}

fn roster() -> Slots {
    serde_json::from_value(json!({(name()):{
        "aura.role":"queue-runner","aura.queue-v1":"11:7:main","aura.snapshot":"clean",
        "aura.release":"b".repeat(64)}}))
    .unwrap()
}

#[test]
fn selection_requires_one_distinct_enrolled_slot_and_pinned_requests() {
    let mut req = request();
    assert!(req.validate().is_ok());
    assert!(req.slot(&roster(), "tenant", 7).is_ok());
    assert!(req.slot(&roster(), "tenant", 8).is_err());
    let mut slots = roster();
    slots.insert("duplicate".into(), slots[&name()].clone());
    assert!(req.slot(&slots, "tenant", 7).is_err());
    req.target = "other".into();
    assert!(req.slot(&roster(), "tenant", 7).is_err());
    req.target = "main'".into();
    assert!(req.validate().is_err());
    req.target = "main".into();
    for action in [
        "stage",
        "restart",
        "exec",
        "refresh",
        "page",
        "release-if-drained",
    ] {
        req.action = action.into();
        assert!(req.validate().is_err());
    }
}

fn github_service() -> GithubService {
    let fake = FakeGithub::default();
    fake.add_user("c1", 7, "octo", &[5]);
    fake.install(
        5,
        "acme",
        &[
            ("contents", "write"),
            ("pull_requests", "write"),
            ("workflows", "write"),
            ("statuses", "write"),
        ],
        &[(11, "acme/app")],
    );
    fake.set_role("acme/app", "octo", 7, "write");
    GithubService::new(
        Arc::new(fake),
        42,
        "test",
        "fixture",
        "https://test.invalid",
    )
}

fn selection<'a>(hubs: &'a CloudHubs, github: &'a GithubService) -> Selection<'a> {
    Selection {
        runner_trace: Some("0123456789abcdef0123456789abcdef"),
        hubs,
        github,
        identity: "user",
        tenant: "tenant".into(),
        link: GithubLink {
            github_user_id: 7,
            login: "octo".into(),
            linked_at_ms: 123,
            repos: vec![],
        },
        slot: request().slot(&roster(), "tenant", 7).unwrap(),
        reservation: None,
        release: serde_json::from_value::<CloudBuildSource>(
            json!({"build":"a".repeat(16),"sha256":"b".repeat(64),
            "commit":"c".repeat(40),"holder":"holder","capability":"d".repeat(64)}),
        )
        .unwrap()
        .into(),
        request: request(),
    }
}

#[tokio::test]
async fn allocation_is_one_shot_and_dispatch_requires_the_installed_process_and_live_lease() {
    let boxd = FakeBoxd::new();
    boxd.put_machine(FakeBoxd::holder("holder"));
    let hubs = CloudHubs {
        slots: None,
        recovery: Default::default(),
        coordinator_slots: false,
        boxd: Arc::new(boxd.clone()),
        api_origin: "https://test.invalid".into(),
        makings: Arc::new(MemoryMakings::default()),
        launches: Arc::new(crate::launches::MakingsLaunches::new(Arc::new(
            MemoryMakings::default(),
        ))),
        clock: Arc::new(|| 1_800_000_000_000),
        budget: Duration::from_secs(5),
    };
    let github = github_service();
    let mut selection = selection(&hubs, &github);
    let answer = json!({"name":name(),"instance_id":"fake:2","repository":"acme/app",
        "repository_id":11,"target":"main","build":"a".repeat(16),"process_id":"1".repeat(64),
        "lease":null,"result":null,"node_token":"must never be forwarded"});
    boxd.state().claim_reply = Some(
        json!({"node_id":name(),"port":8080,"sealed":0,
        "protocol":2,"build":"a".repeat(16)})
        .to_string(),
    );
    boxd.state().queue_reply = Some(answer.to_string());
    for _ in 0..2 {
        let response = selection.run().await.unwrap();
        assert!(response.get("node_token").is_none());
        assert_eq!(response["identity_id"], "user");
    }
    assert_eq!(
        boxd.calls()
            .iter()
            .filter(|c| c.starts_with("CreateVm"))
            .count(),
        1
    );
    assert!(!boxd.calls().join("").contains(&"d".repeat(64)));
    check_diagnostics(&boxd, &selection).await;
    check_dispatch(&boxd, &mut selection, answer).await;
}

async fn check_dispatch(boxd: &FakeBoxd, selection: &mut Selection<'_>, mut answer: Value) {
    let req = &mut selection.request;
    req.instance_id = Some("fake:2".into());
    req.process_id = Some("1".repeat(64));
    req.epoch = Some(25);
    req.action = "stage".into();
    req.body = json!({"owner":"hub:local","paused":null,"entries":[]});
    answer["result"] = json!({"entries":[],"repository_id":11,"owner":format!("runner:{}",name())});
    boxd.state().queue_reply = Some(answer.to_string());
    assert!(selection.run().await.is_ok());
    selection.request.action = "page".into();
    selection.request.body = json!({"finished":0});
    assert!(selection.run().await.is_err());
    answer["lease"] =
        json!({"owner":format!("runner:{}",name()),"epoch":26,"expires_at":"2028-01-01T00:00:00Z"});
    boxd.state().queue_reply = Some(answer.to_string());
    assert!(selection.run().await.is_err());
    selection.request.epoch = Some(26);
    assert!(selection.run().await.is_ok());
    answer["process_id"] = json!("2".repeat(64));
    boxd.state().queue_reply = Some(answer.to_string());
    assert!(selection.run().await.is_err());
    let same_name = boxd.state().machines[&name()].clone();
    boxd.put_machine(same_name);
    assert!(selection.run().await.is_err());
    assert!(!boxd
        .calls()
        .iter()
        .any(|c| c.starts_with("DestroyVm") || c.starts_with("HibernateVm")));
}

#[test]
fn only_exact_final_http_metadata_counts() {
    assert_eq!(dispatch::http_status(b"\xff\naura-http:403\n"), Some(403));
    for bad in [
        "",
        "aura-http:000\n",
        "aura-http:600\n",
        "aura-http:20x\n",
        "aura-http:2000\n",
        "aura-http:200\nextra\n",
        "aura-http:200",
    ] {
        assert_eq!(dispatch::http_status(bad.as_bytes()), None);
    }
}

fn expected_reason(status: u16, code: &str) -> &'static str {
    match (status, code) {
        (403, _) => "node_access",
        (409, "process_changed") => "receipt",
        (409, "already_staged") => "stage_occupied",
        (409, _) => "node_conflict",
        _ => "dispatch",
    }
}

async fn check_diagnostics(boxd: &FakeBoxd, selection: &Selection<'_>) {
    let logs = LogBuffer::default();
    let _guard = tracing::subscriber::set_default(logs.subscriber());
    for (status, body, code) in [
        (403, "no staged runner", "unknown"),
        (200, "private-body", "unknown"),
        (409, "managed runner process changed", "process_changed"),
        (409, "runner already staged", "already_staged"),
        (409, "no staged runner private-data", "unknown"),
        (409, "", "unknown"),
    ] {
        let pin = (status != 403).then_some("private-pin");
        let phase = match pin {
            Some(_) => "pinned",
            None => "initial_probe",
        };
        let (exit_code, failure) = if status == 200 {
            (0, "json")
        } else {
            (22, "exit")
        };
        guest_response(boxd, exit_code, status, body);
        let result = selection
            .dispatch(
                "fake:2",
                json!({"action":"probe","body":"private-input"}),
                pin,
            )
            .await;
        let Err(Error::Managed(reason)) = result else {
            panic!("expected fleet refusal")
        };
        assert_eq!(reason.code(), expected_reason(status, code));
        let text = String::from_utf8(std::mem::take(&mut *logs.0.lock().unwrap())).unwrap();
        for field in [
            "operation=\"prepare\"".to_owned(),
            format!("rejection_code=\"{code}\""),
            format!("phase=\"{phase}\""),
            format!("failure=\"{failure}\""),
            format!("vm_exit={exit_code}"),
            format!("http_status={status}"),
            format!("runner_trace=\"{}\"", selection.runner_trace.unwrap()),
        ] {
            assert!(text.contains(&field), "missing {field}");
        }
        assert!(body.is_empty() || !text.contains(body));
        assert!(!text.contains("private-") && !text.contains("fake:2"));
    }
    boxd.state().guest_exec = None;
}

#[derive(Clone, Default)]
struct LogBuffer(Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for LogBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl LogBuffer {
    fn subscriber(&self) -> impl tracing::Subscriber + 'static {
        tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_writer({
                let buffer = self.clone();
                move || buffer.clone()
            })
            .finish()
    }
}

fn guest_response(boxd: &FakeBoxd, exit_code: i32, status: u16, body: &'static str) {
    boxd.state().guest_exec = Some(Arc::new(move |command, _, _| {
        assert!(command.contains("%{stderr}\\naura-http:%{http_code}"));
        crate::cloud_hubs::boxd::ExecOut {
            exit_code,
            stdout: body.as_bytes().to_vec(),
            stderr: format!("private-error\naura-http:{status}\n").into_bytes(),
        }
    }));
}
