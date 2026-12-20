use super::*;
use crate::boot::BootEvent;
use aura_config::BoxdToken;
use axum::http::StatusCode as Status;
use axum::routing::get;
use axum::{Json, Router};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

fn setup(state: SetupState) -> WorkspaceSetup {
    WorkspaceSetup {
        state,
        ..WorkspaceSetup::default()
    }
}

/// Wait for the setup of a node that answers `answers` in turn (the
/// last one from then on): what the placement's console was told, and
/// how often the node was asked.
async fn waited(answers: Vec<Result<WorkspaceSetup, Status>>) -> (Vec<BootEvent>, usize) {
    let asked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    let app = Router::new().route(
        SETUP_PATH,
        get(move || {
            let at = count.fetch_add(1, Ordering::SeqCst).min(answers.len() - 1);
            let answer = answers[at].clone();
            async move { answer.map(Json) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let node = NodeClient::new("fixture-node", base, BoxdToken::new("t"));
    let (boot, mut events) = BootReporter::channel();
    await_setup(&node, &boot).await;
    server.abort();
    drop(boot);
    let mut told = Vec::new();
    while let Some(event) = events.recv().await {
        told.push(event);
    }
    (told, asked.load(Ordering::SeqCst))
}

fn fact(told: &[BootEvent]) -> Option<&str> {
    told.iter().find_map(|event| match event {
        BootEvent::Fact { key, value } if key == "build tools" => Some(value.as_str()),
        _ => None,
    })
}

fn waits(told: &[BootEvent]) -> Vec<&str> {
    told.iter()
        .filter_map(|event| match event {
            BootEvent::Waiting { what, .. } => what.as_deref(),
            _ => None,
        })
        .collect()
}

fn logged(told: &[BootEvent]) -> String {
    told.iter()
        .filter_map(|event| match event {
            BootEvent::Log { line, .. } => Some(line.as_str()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_placement_waits_while_the_setup_runs_and_says_how_long_it_took() {
    let done = WorkspaceSetup {
        secs: 42,
        ..setup(SetupState::Done)
    };
    let running = setup(SetupState::Running);
    let (told, asked) = waited(vec![Ok(running.clone()), Ok(running), Ok(done)]).await;
    assert_eq!(asked, 3);
    let shown = waits(&told);
    assert!(shown[0].contains("installing the project's build tools"));
    assert_eq!(fact(&told), Some("installed in 42s"));
    assert_eq!(logged(&told), "");
}

#[tokio::test]
async fn a_failed_setup_is_shown_with_its_reason() {
    let failed = WorkspaceSetup {
        secs: 3,
        reason: Some("ended with exit 100".to_string()),
        log: "Reading package lists...\nE: Unable to locate package".to_string(),
        ..setup(SetupState::Failed)
    };
    let (told, _) = waited(vec![Ok(setup(SetupState::Running)), Ok(failed)]).await;
    assert_eq!(fact(&told), Some("not installed: ended with exit 100"));
    let line = logged(&told);
    assert!(line.contains("ended with exit 100"), "{line}");
    assert!(line.contains("E: Unable to locate package"), "{line}");
    assert!(line.contains("starts without"), "{line}");
}

#[tokio::test]
async fn an_older_node_and_a_project_without_the_script_show_nothing() {
    for answer in [Err(Status::NOT_FOUND), Ok(setup(SetupState::None))] {
        let (told, asked) = waited(vec![answer]).await;
        assert_eq!(asked, 1);
        assert!(told.is_empty(), "{told:?}");
    }
}

#[tokio::test]
async fn a_node_that_cannot_be_asked_is_given_up_on() {
    let (told, asked) = waited(vec![Err(Status::INTERNAL_SERVER_ERROR)]).await;
    assert_eq!(asked, FAILED_ASKS as usize);
    assert!(told.is_empty(), "{told:?}");
}

#[tokio::test]
async fn a_setup_still_running_when_the_wait_ends_goes_on_by_itself() {
    let (told, asked) = waited(vec![Ok(setup(SetupState::Running))]).await;
    assert!(asked > 2, "{asked}");
    assert_eq!(fact(&told), Some("still installing"));
    assert!(logged(&told).contains("still running"));
}
