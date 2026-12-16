//! A plan call names its agent, so the plan's accounts keep each agent's
//! calls together, and a call another account served is no retry.

use super::*;
use aura_model::plan_pool::{PlanSwitchNotice, SwitchReason};
use aura_model::{ModelResponse, Plan, ReasonerError, RetryInfo};
use std::sync::Mutex;

/// Keeps each call's plan affinity; tells of a switch, then fails.
#[derive(Default)]
struct SwitchedThenFailed(Mutex<Vec<Option<String>>>);

#[async_trait::async_trait]
impl ModelProvider for SwitchedThenFailed {
    fn name(&self) -> &'static str {
        "anthropic"
    }

    async fn complete(&self, request: ModelRequest) -> Result<ModelResponse, ReasonerError> {
        self.0.lock().unwrap().push(request.plan_affinity.clone());
        aura_model::emit_retry(RetryInfo {
            reason: "plan_switch".to_string(),
            attempt: 1,
            wait_ms: 0,
            provider: "anthropic".to_string(),
            model: "claude/claude-opus-4-7".to_string(),
            status: None,
            message: None,
            plan_fallback: None,
            plan_switch: Some(PlanSwitchNotice {
                plan: Plan::Claude,
                from: "a@x.com".to_string(),
                to: "b@x.com".to_string(),
                reason: SwitchReason::Limit,
                window: Some("5h".to_string()),
                until: None,
            }),
        });
        Err(ReasonerError::Internal("down".to_string()))
    }

    async fn health_check(&self) -> bool {
        true
    }
}

#[tokio::test]
async fn a_call_names_its_agent_and_a_switch_is_no_retry() {
    let db_dir = TempDir::new().unwrap();
    let ws_dir = TempDir::new().unwrap();
    let agent_id = AgentId::generate();
    let store: Arc<dyn Store> = Arc::new(RocksStore::open(db_dir.path(), false).unwrap());
    let provider = Arc::new(SwitchedThenFailed::default());
    let config = KernelConfig {
        workspace_base: ws_dir.path().to_path_buf(),
        ..KernelConfig::default()
    };
    let kernel = Kernel::new(
        store.clone(),
        provider.clone(),
        ExecutorRouter::new(),
        config,
        agent_id,
    )
    .unwrap();
    let request = ModelRequest::builder("claude/claude-opus-4-7", "system")
        .message(aura_model::Message::user("hello"))
        .try_build()
        .unwrap();
    let _ = kernel.reason(request).await;
    assert_eq!(
        *provider.0.lock().unwrap(),
        [Some(agent_id.to_hex())],
        "the call carries its agent"
    );
    let entries = store.scan_record(agent_id, 1, 10).unwrap();
    assert_eq!(reasoning_payload(&entries[0])["attempts"], 1);
}
