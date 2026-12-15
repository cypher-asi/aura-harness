//! The plan-limit fallback with stub providers and a fixed clock.

use super::*;
use crate::plan_fallback::{PlanFallbackNotice, REASON_FALLBACK, REASON_RESTORED};
use crate::{LimitReached, Message, MockProvider, ModelRequestKind, Plan, RetryInfo};
use std::sync::atomic::{AtomicU64, Ordering};

const NOW: u64 = 1_000_000;
const RESETS_AT: u64 = NOW + 3 * 3600;

/// A provider that refuses its first `limited` calls with a plan limit,
/// answers the rest, and keeps the model and token of each call.
struct Stub {
    limited: Mutex<usize>,
    seen: Mutex<Vec<(String, Option<String>, usize)>>,
    reply: MockProvider,
}

impl Stub {
    fn new(limited: usize) -> Arc<Self> {
        Arc::new(Self {
            limited: Mutex::new(limited),
            seen: Mutex::new(Vec::new()),
            reply: MockProvider::simple_response("ok"),
        })
    }

    fn calls(&self) -> Vec<(String, Option<String>, usize)> {
        self.seen.lock().unwrap().clone()
    }
}

fn limit() -> ReasonerError {
    ReasonerError::LimitReached(Box::new(LimitReached {
        plan: Some(Plan::Claude),
        status: 429,
        window: Some("5h".to_string()),
        resets_at: Some(RESETS_AT),
        wait: None,
        message: "rate_limit_error".to_string(),
        request_id: None,
        extra_usage: None,
        account: None,
    }))
}

#[async_trait]
impl ModelProvider for Stub {
    fn name(&self) -> &'static str {
        "stub"
    }

    async fn complete(&self, request: ModelRequest) -> Result<ModelResponse, ReasonerError> {
        self.seen.lock().unwrap().push((
            request.model.to_string(),
            request.auth_token.clone(),
            request.messages.len(),
        ));
        let refuse = {
            let mut left = self.limited.lock().unwrap();
            let refuse = *left > 0;
            *left = left.saturating_sub(1);
            refuse
        };
        if refuse {
            return Err(limit());
        }
        self.reply.complete(request).await
    }

    async fn health_check(&self) -> bool {
        true
    }
}

struct Setup {
    provider: RoutedProvider,
    claude: Arc<Stub>,
    router: Arc<Stub>,
    clock: Arc<AtomicU64>,
}

fn setup(fallback: PlanLimitFallback, plan_limited: usize) -> Setup {
    let (claude, router) = (Stub::new(plan_limited), Stub::new(0));
    let clock = Arc::new(AtomicU64::new(NOW));
    let read = Arc::clone(&clock);
    let provider = RoutedProvider::new(
        Arc::new(MockProvider::simple_response("local")),
        router.clone(),
    )
    .with_claude(claude.clone())
    .with_plan_limit_fallback(fallback)
    .with_clock(move || read.load(Ordering::SeqCst));
    Setup {
        provider,
        claude,
        router,
        clock,
    }
}

fn request(token: Option<&str>) -> ModelRequest {
    ModelRequest::builder("claude/claude-opus-4-7", "system")
        .message(Message::user("hi"))
        .message(Message::assistant("hello"))
        .message(Message::user("go on"))
        .request_kind(ModelRequestKind::Chat)
        .auth_token(token.map(str::to_string))
        .try_build()
        .expect("valid request")
}

/// Run `provider.complete(request)` and collect what it told the caller.
async fn complete(
    provider: &RoutedProvider,
    request: ModelRequest,
) -> (Result<ModelResponse, ReasonerError>, Vec<RetryInfo>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let observer: crate::RetryObserver = Arc::new(move |info| sink.lock().unwrap().push(info));
    let result = crate::DEBUG_RETRY_OBSERVER
        .scope(observer, provider.complete(request))
        .await;
    let infos = seen.lock().unwrap().clone();
    (result, infos)
}

fn notice(info: &RetryInfo) -> &PlanFallbackNotice {
    info.plan_fallback.as_ref().expect("a plan fallback notice")
}

#[tokio::test]
async fn with_the_fallback_off_a_limit_fails_as_today() {
    let s = setup(PlanLimitFallback::Off, 1);
    let (result, infos) = complete(&s.provider, request(Some("zos-jwt"))).await;
    let err = result.unwrap_err();
    assert_eq!(err.to_string(), limit().to_string());
    assert!(err.limit_reached().is_some());
    assert_eq!(s.claude.calls().len(), 1);
    assert!(s.router.calls().is_empty(), "the router is never asked");
    assert!(infos.is_empty());
}

#[tokio::test]
async fn with_it_on_a_limit_retries_once_on_the_twin_and_succeeds() {
    let s = setup(PlanLimitFallback::Zos, 1);
    let (result, infos) = complete(&s.provider, request(Some("zos-jwt"))).await;
    result.expect("the twin answers");
    assert_eq!(s.claude.calls().len(), 1, "one plan call");
    assert_eq!(
        s.router.calls(),
        [(
            "aura-claude-opus-4-7".to_string(),
            Some("zos-jwt".to_string()),
            3
        )],
        "one twin call, with the zOS sign-in and the whole conversation"
    );
    assert_eq!(infos.len(), 1);
    assert_eq!(infos[0].reason, REASON_FALLBACK);
    assert_eq!(
        notice(&infos[0]),
        &PlanFallbackNotice {
            model: "claude/claude-opus-4-7".to_string(),
            twin: "aura-claude-opus-4-7".to_string(),
            until: RESETS_AT,
            restored: false,
        }
    );
}

#[tokio::test]
async fn an_agent_can_opt_in_over_an_off_default_and_out_over_an_on_one() {
    let s = setup(PlanLimitFallback::Off, 1);
    let mut opted_in = request(Some("zos-jwt"));
    opted_in.plan_limit_fallback = Some(PlanLimitFallback::Zos);
    complete(&s.provider, opted_in)
        .await
        .0
        .expect("on the twin");
    assert_eq!(s.router.calls().len(), 1);

    let s = setup(PlanLimitFallback::Zos, 1);
    let mut opted_out = request(Some("zos-jwt"));
    opted_out.plan_limit_fallback = Some(PlanLimitFallback::Off);
    assert!(complete(&s.provider, opted_out).await.0.is_err());
    assert!(s.router.calls().is_empty());
}

#[tokio::test]
async fn without_a_zos_sign_in_there_is_no_fallback() {
    for token in [None, Some(""), Some("  ")] {
        let s = setup(PlanLimitFallback::Zos, 1);
        let (result, infos) = complete(&s.provider, request(token)).await;
        assert_eq!(result.unwrap_err().to_string(), limit().to_string());
        assert!(s.router.calls().is_empty(), "{token:?}");
        assert!(infos.is_empty());
    }
}

#[tokio::test]
async fn the_twin_serves_until_the_reset_then_calls_go_back_to_the_plan() {
    let s = setup(PlanLimitFallback::Zos, 1);
    complete(&s.provider, request(Some("zos-jwt")))
        .await
        .0
        .expect("on the twin");

    // Before the reset: straight to the twin, the plan isn't asked.
    s.clock.store(RESETS_AT - 1, Ordering::SeqCst);
    let (result, infos) = complete(&s.provider, request(Some("zos-jwt"))).await;
    result.expect("on the twin");
    assert_eq!(s.claude.calls().len(), 1);
    assert_eq!(s.router.calls().len(), 2);
    assert_eq!(infos.len(), 1);
    assert!(!notice(&infos[0]).restored);

    // After it: back on the plan, which says so once.
    s.clock.store(RESETS_AT, Ordering::SeqCst);
    let (result, infos) = complete(&s.provider, request(Some("zos-jwt"))).await;
    result.expect("on the plan");
    assert_eq!(s.claude.calls().len(), 2);
    assert_eq!(s.router.calls().len(), 2);
    assert_eq!(infos.len(), 1);
    assert_eq!(infos[0].reason, REASON_RESTORED);
    assert!(notice(&infos[0]).restored);

    let (_, infos) = complete(&s.provider, request(Some("zos-jwt"))).await;
    assert!(infos.is_empty(), "said once");
    assert_eq!(s.claude.calls().len(), 3);
}

#[tokio::test]
async fn other_routes_never_fall_back() {
    let s = setup(PlanLimitFallback::Zos, 0);
    let mut router_call = request(Some("zos-jwt"));
    router_call.model = ModelName::from("aura-claude-opus-4-7".to_string());
    complete(&s.provider, router_call).await.0.expect("router");
    assert!(s.claude.calls().is_empty());
    assert_eq!(s.router.calls().len(), 1);
}
