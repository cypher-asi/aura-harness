use super::*;
use aura_client::{transport::Endpoint, Action, Command, Conversation, Location};
use axum::http::StatusCode;
use std::collections::BTreeMap;
use tempfile::TempDir;

pub(crate) struct Identities;
#[async_trait::async_trait]
impl auth::Identity for Identities {
    async fn user(&self, token: &str) -> Result<String, StatusCode> {
        match token {
            "phone" | "desktop" => Ok("account-a".into()),
            "other" => Ok("account-b".into()),
            _ => Err(StatusCode::UNAUTHORIZED),
        }
    }
}

pub(crate) async fn instance(
    dir: &TempDir,
) -> (
    Endpoint,
    Shared,
    mpsc::Receiver<UiEvent>,
    tokio::task::JoinHandle<()>,
) {
    let file = dir.path().join("account.json");
    let journal = commands::Journal::load(&file).unwrap();
    let mut chat = Conversation::default();
    if let Some(d) = journal.drafts.get("alpha") {
        chat.draft.clone_from(d);
    }
    let (state, _) = watch::channel(Snapshot {
        revision: Uuid::new_v4(),
        account: Account {
            coordinator: "alpha".into(),
            location: Some(Location::Cloud),
            agents: BTreeMap::from([("alpha".into(), chat)]),
            ..Default::default()
        },
    });
    let (events, rx) = mpsc::channel(8);
    let svc = Arc::new(Service {
        epoch: Uuid::new_v4(),
        owner: auth::Owner::new("account-a".into(), Box::new(Identities)),
        host: placement::Host::cloud(),
        events,
        state,
        journal: Mutex::new(journal),
        file,
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let api = router(svc.clone());
    let task = tokio::spawn(async move {
        axum::serve(listener, api).await.unwrap();
    });
    (Endpoint::new(&url).unwrap(), svc, rx, task)
}

pub(crate) fn cmd(action: Action) -> Command {
    Command {
        id: Uuid::new_v4(),
        agent: "alpha".into(),
        action,
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)] // One ordered two-device and service-restart scenario.
async fn two_devices_share_state_retry_and_authorization() {
    let dir = tempfile::tempdir().unwrap();
    let (desktop, svc, mut events, server) = instance(&dir).await;
    let phone = Endpoint::new(desktop.origin()).unwrap();
    for (token, status) in [("other", 403), ("invalid", 401)] {
        let e = phone.snapshot(token, None).await.unwrap_err();
        assert_eq!(
            e.downcast_ref::<reqwest::Error>()
                .unwrap()
                .status()
                .unwrap()
                .as_u16(),
            status
        );
    }
    let file = aura_client::Upload::new("change.txt", "text/plain", b"hello from desktop");
    let saved = cmd(Action::SaveDraft {
        uploads: vec![file.clone()],
        text: "Review the change".into(),
        version: 0,
    });
    desktop.command("desktop", &saved).await.unwrap();
    let state = phone.snapshot("phone", None).await.unwrap().unwrap();
    assert_eq!(
        state.account.agents["alpha"].draft.text,
        "Review the change"
    );
    assert!(phone
        .command(
            "phone",
            &cmd(Action::SaveDraft {
                uploads: vec![],
                text: "Stale".into(),
                version: 0
            })
        )
        .await
        .is_err());
    assert_eq!(state.account.agents["alpha"].draft.uploads, vec![file]);
    let send = cmd(Action::Send {
        uploads: state.account.agents["alpha"].draft.uploads.clone(),
        text: "Review the change".into(),
        draft_version: 1,
    });
    phone.command("phone", &send).await.unwrap();
    desktop.command("desktop", &send).await.unwrap();
    assert!(
        matches!(events.recv().await,Some(UiEvent::UserMessage {text,attachments,..}) if text=="Review the change [file 1]" && attachments[0].data.as_ref()==b"hello from desktop")
    );
    assert!(events.try_recv().is_err());
    let mut focus = "alpha".into();
    svc.state.send_modify(|s| {
        projection::apply(
            &mut s.account,
            &mut focus,
            aura_ui::UiCommand::RequestApproval {
                id: "req".into(),
                tool: "test".into(),
                description: "Run tests".into(),
                always: String::new(),
            },
        );
        s.revision = Uuid::new_v4();
    });
    let seen = phone
        .snapshot("phone", Some(state.revision))
        .await
        .unwrap()
        .unwrap();
    assert!(seen.account.agents["alpha"].approvals.contains_key("req"));
    let decision = cmd(Action::Respond {
        request: "req".into(),
        allow: true,
    });
    phone.command("phone", &decision).await.unwrap();
    assert!(matches!(events.recv().await,Some(UiEvent::Approve(id)) if id=="req"));
    assert!(desktop
        .command(
            "desktop",
            &cmd(Action::Respond {
                request: "req".into(),
                allow: false
            })
        )
        .await
        .is_err());
    assert!(events.try_recv().is_err());
    server.abort();
    let (restarted, _, mut after, _) = instance(&dir).await;
    assert!(restarted.command("phone", &send).await.is_err());
    restarted.command("phone", &saved).await.unwrap();
    assert!(after.try_recv().is_err());
    assert_eq!(
        restarted
            .snapshot("phone", None)
            .await
            .unwrap()
            .unwrap()
            .account
            .agents["alpha"]
            .draft
            .version,
        2
    );
}

mod harness;

#[tokio::test]
async fn channel_opens_before_its_agent_transcript_and_preserves_member_drafts() {
    use aura_ui::events::{AgentSummary, ChannelSummary, UiCommand};
    let dir = tempfile::tempdir().unwrap();
    let (endpoint, svc, mut events, server) = instance(&dir).await;
    svc.state.send_modify(|s| {
        let mut focus = String::new();
        projection::apply(
            &mut s.account,
            &mut focus,
            UiCommand::SetChannels(vec![ChannelSummary {
                id: "eng".into(),
                coordinator_id: "lead".into(),
                members: vec![AgentSummary {
                    id: "member".into(),
                    name: "Reviewer".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }]),
        );
        projection::apply(&mut s.account, &mut focus, UiCommand::SetAgents(vec![]));
    });
    let command = Command {
        id: Uuid::new_v4(),
        agent: "lead".into(),
        action: Action::OpenChannel {
            channel: "eng".into(),
        },
    };
    endpoint.command("phone", &command).await.unwrap();
    assert!(matches!(events.recv().await,Some(UiEvent::OpenChannel(id)) if id=="eng"));
    assert_eq!(svc.state.borrow().account.agents["member"].name, "Reviewer");
    server.abort();
}

mod chat;
