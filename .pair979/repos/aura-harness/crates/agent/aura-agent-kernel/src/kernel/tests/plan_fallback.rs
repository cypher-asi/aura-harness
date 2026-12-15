//! A `claude/*` call the plan-limit fallback served on its zOS twin is
//! recorded under the twin, so its tokens are priced and counted as
//! aura-gateway (zOS) usage rather than the Claude plan's.

use super::*;
use aura_model::{
    LimitReached, Message, ModelResponse, Plan, PlanLimitFallback, ReasonerError, RoutedProvider,
};

const PLAN_MODEL: &str = "claude/claude-opus-4-7";
const TWIN: &str = "aura-claude-opus-4-7";

/// A Claude plan whose limit is reached for every call.
struct LimitedPlan;

#[async_trait::async_trait]
impl ModelProvider for LimitedPlan {
    fn name(&self) -> &'static str {
        "limited-plan"
    }

    async fn complete(&self, _request: ModelRequest) -> Result<ModelResponse, ReasonerError> {
        Err(ReasonerError::LimitReached(Box::new(LimitReached {
            plan: Some(Plan::Claude),
            status: 429,
            window: Some("5h".to_string()),
            resets_at: None,
            wait: None,
            message: "rate_limit_error".to_string(),
            request_id: None,
            extra_usage: None,
            account: None,
        })))
    }

    async fn health_check(&self) -> bool {
        true
    }
}

/// A kernel over a routed provider whose Claude plan is `plan`, with the
/// zOS fallback on.
fn kernel_on(plan: Arc<dyn ModelProvider + Send + Sync>) -> (Kernel, TempDir, TempDir) {
    let db_dir = TempDir::new().unwrap();
    let ws_dir = TempDir::new().unwrap();
    let store: Arc<dyn Store> = Arc::new(RocksStore::open(db_dir.path(), false).unwrap());
    let routed = RoutedProvider::new(
        Arc::new(MockProvider::simple_response("local")),
        Arc::new(MockProvider::simple_response("from the twin")),
    )
    .with_claude(plan)
    .with_plan_limit_fallback(PlanLimitFallback::Zos);
    let config = KernelConfig {
        workspace_base: ws_dir.path().to_path_buf(),
        ..KernelConfig::default()
    };
    let kernel = Kernel::new(
        store,
        Arc::new(routed),
        ExecutorRouter::new(),
        config,
        AgentId::generate(),
    )
    .unwrap();
    (kernel, db_dir, ws_dir)
}

fn plan_request() -> ModelRequest {
    ModelRequest::builder(PLAN_MODEL, "system")
        .message(Message::user("hello"))
        .auth_token(Some("zos-jwt".to_string()))
        .try_build()
        .unwrap()
}

#[tokio::test]
async fn a_call_served_by_the_twin_is_recorded_under_the_twin() {
    let (kernel, _db, _ws) = kernel_on(Arc::new(LimitedPlan));
    let done = kernel.reason(plan_request()).await.unwrap();
    assert_eq!(reasoning_payload(&done.entry)["route"], TWIN);
}

#[tokio::test]
async fn a_streamed_call_served_by_the_twin_is_recorded_under_the_twin() {
    let (kernel, _db, _ws) = kernel_on(Arc::new(LimitedPlan));
    let (handle, _stream) = kernel.reason_streaming(plan_request()).await.unwrap();
    let entry = handle
        .record_completed(
            "claude-opus-4-7",
            aura_model::StopReason::EndTurn,
            &aura_model::Usage::new(1_000, 100),
            &[],
            "",
            None,
        )
        .unwrap();
    assert_eq!(reasoning_payload(&entry)["route"], TWIN);
}

#[tokio::test]
async fn a_call_its_plan_served_keeps_the_plan_route() {
    let (kernel, _db, _ws) = kernel_on(Arc::new(MockProvider::simple_response("from the plan")));
    let done = kernel.reason(plan_request()).await.unwrap();
    assert_eq!(reasoning_payload(&done.entry)["route"], PLAN_MODEL);
}
