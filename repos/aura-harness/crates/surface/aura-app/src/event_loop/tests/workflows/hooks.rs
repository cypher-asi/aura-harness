//! Webhook ignitions.

use super::*;

/// POST `body` to webhook `hook` of `router` with `secret`; the status.
pub(super) async fn post_hook(
    router: &axum::Router,
    hook: &str,
    secret: Option<&str>,
    body: Vec<u8>,
) -> u16 {
    use tower::ServiceExt;
    let mut request = axum::http::Request::post(format!("/hooks/{hook}"));
    if let Some(secret) = secret {
        request = request.header("authorization", format!("Bearer {secret}"));
    }
    let request = request.body(axum::body::Body::from(body)).unwrap();
    router
        .clone()
        .oneshot(request)
        .await
        .unwrap()
        .status()
        .as_u16()
}

#[tokio::test]
async fn a_webhook_needs_its_secret_and_an_enabled_workflow() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let (id, url, secret) = hooked(&mut state, &links, &mut commands).await;
    let store = state.hub.workflows.store.clone().unwrap();
    assert_eq!(url, "http://127.0.0.1:19899/hooks/h1");
    assert_ne!(
        store.hook("h1").unwrap().unwrap().secret_hash,
        secret,
        "only a hash is kept"
    );

    let router = crate::event_loop::workflows::test_hooks(
        crate::event_loop::workflows::test_session(&state),
    );
    let json = |v: serde_json::Value| v.to_string().into_bytes();
    assert_eq!(post_hook(&router, "h1", None, Vec::new()).await, 401);
    assert_eq!(
        post_hook(&router, "h1", Some("wrong"), Vec::new()).await,
        401
    );
    assert_eq!(
        post_hook(&router, "nope", Some(&secret), Vec::new()).await,
        401
    );
    assert_eq!(
        post_hook(&router, "h1", Some(&secret), Vec::new()).await,
        409,
        "disabled"
    );
    store.edit(&id, 2, |w| w.enabled = true).unwrap();
    let big = vec![b' '; crate::event_loop::workflows::MAX_HOOK_BODY + 1];
    assert_eq!(post_hook(&router, "h1", Some(&secret), big).await, 413);
    assert_eq!(
        post_hook(
            &router,
            "h1",
            Some(&secret),
            json(serde_json::json!({"topic": "x"}))
        )
        .await,
        202
    );
    let fired = first_run(&store, &id).await.fired_by;
    assert_eq!(fired, aura_core_workflows::IgnitionFireKind::Webhook);
}

/// The first run of `id`, once it is recorded.
async fn first_run(
    store: &aura_store_db::workflows::WorkflowStore,
    id: &WorkflowId,
) -> aura_core_workflows::RunSummary {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(run) = store.runs(id, None, 1).unwrap().into_iter().next() {
                break run;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the run starts")
}

#[tokio::test]
async fn a_webhook_takes_a_limited_number_of_calls_a_minute() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let (_, _, secret) = hooked(&mut state, &links, &mut commands).await;
    let router = crate::event_loop::workflows::test_hooks(
        crate::event_loop::workflows::test_session(&state),
    );
    for _ in 0..crate::event_loop::workflows::MAX_HOOK_CALLS {
        let status = post_hook(&router, "h1", Some(&secret), b"{bad".to_vec()).await;
        assert_eq!(status, 400, "counted, then refused as not JSON");
    }
    let status = post_hook(&router, "h1", Some(&secret), b"{bad".to_vec()).await;
    assert_eq!(status, 429);
}

/// A workflow started by webhook `h1`, with its secret made; its id, the
/// URL and the secret.
pub(super) async fn hooked(
    state: &mut LoopState<'_>,
    links: &mpsc::Sender<auth::LinkOutcome>,
    commands: &mut mpsc::Receiver<UiCommand>,
) -> (WorkflowId, String, String) {
    use aura_core_workflows::{Ignition, NodeKind};
    let id = saved_two_steps(state, links, commands, "Hooked").await;
    let store = state.hub.workflows.store.clone().unwrap();
    store
        .edit(&id, 1, |w| {
            w.graph.nodes[0].kind = NodeKind::Ignition(Ignition::Webhook {
                hook_id: "h1".into(),
            });
        })
        .unwrap();
    state.hub.workflows.live.set_hook_port(19899);
    ask(state, links, R::RotateWebhookSecret { id: id.clone() }).await;
    let (url, secret) = updates(commands)
        .into_iter()
        .find_map(|u| match u {
            U::WebhookSecret { url, secret, .. } => Some((url, secret)),
            _ => None,
        })
        .expect("a secret");

    (id, url, secret)
}
