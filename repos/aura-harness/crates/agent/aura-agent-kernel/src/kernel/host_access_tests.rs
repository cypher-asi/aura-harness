//! `KernelConfig::host_access_at_yolo`: at `yolo` and `xyolo` a kernel
//! built with it runs its tool calls with host access and unconfined; at
//! any other level, or built without it, the workspace limits hold.

use super::*;
use crate::{ExecuteContext, Executor, ExecutorError, ExecutorRouter};
use async_trait::async_trait;
use aura_core_modes::ApprovalLevel;
use aura_core_types::{Action, Effect, EffectKind, EffectStatus, ToolProposal, Transaction};
use aura_model::{MockProvider, ModelProvider};
use aura_store_db::{RocksStore, Store};
use std::sync::Mutex as StdMutex;
use tempfile::TempDir;

/// What a tool call's [`ExecuteContext`] said: `(confine_writes, host_access)`.
type Seen = (bool, bool);

/// Succeeds at every call, keeping what its context said.
#[derive(Default)]
struct RecordingExecutor {
    seen: StdMutex<Vec<Seen>>,
}

#[async_trait]
impl Executor for RecordingExecutor {
    async fn execute(
        &self,
        ctx: &ExecuteContext,
        action: &Action,
    ) -> Result<Effect, ExecutorError> {
        self.seen
            .lock()
            .unwrap()
            .push((ctx.confine_writes, ctx.host_access));
        let result = aura_core_types::ToolResult::success("run_command", "ok");
        Ok(Effect::new(
            action.action_id,
            EffectKind::Agreement,
            EffectStatus::Committed,
            serde_json::to_vec(&result).unwrap(),
        ))
    }

    fn can_handle(&self, _action: &Action) -> bool {
        true
    }

    fn name(&self) -> &'static str {
        "recording"
    }
}

struct Harness {
    kernel: Kernel,
    executor: Arc<RecordingExecutor>,
    _db: TempDir,
    _ws: TempDir,
}

fn harness(approval: ApprovalLevel, host_access_at_yolo: bool) -> Harness {
    let db = TempDir::new().unwrap();
    let ws = TempDir::new().unwrap();
    let store: Arc<dyn Store> = Arc::new(RocksStore::open(db.path(), false).unwrap());
    let provider: Arc<dyn ModelProvider + Send + Sync> =
        Arc::new(MockProvider::simple_response("unused"));
    let mut config = KernelConfig {
        workspace_base: ws.path().to_path_buf(),
        host_access_at_yolo,
        ..KernelConfig::default()
    };
    config.policy.approval = approval;
    let executor = Arc::new(RecordingExecutor::default());
    let router = ExecutorRouter::with_executors(vec![executor.clone()]);
    let kernel = Kernel::new(store, provider, router, config, AgentId::generate()).unwrap();
    Harness {
        kernel,
        executor,
        _db: db,
        _ws: ws,
    }
}

fn run_command(id: &str) -> ToolProposal {
    ToolProposal::new(id, "run_command", serde_json::json!({ "program": "true" }))
}

/// What the context of one single-path and one batch-path `run_command`
/// said, in that order.
async fn seen_by_both_paths(h: &Harness) -> Vec<Seen> {
    let tx = Transaction::tool_proposal(h.kernel.agent_id, &run_command("tu-1")).unwrap();
    h.kernel.process_direct(tx).await.unwrap();
    h.kernel
        .process_tools(vec![run_command("tu-2")])
        .await
        .unwrap();
    h.executor.seen.lock().unwrap().clone()
}

#[tokio::test]
async fn host_access_follows_the_flag_and_the_approval_level() {
    // (level, flag, expected (confine_writes, host_access))
    let cases = [
        (ApprovalLevel::Yolo, true, (false, true)),
        (ApprovalLevel::Xyolo, true, (false, true)),
        (ApprovalLevel::Ask, true, (false, false)),
        (ApprovalLevel::Yolo, false, (true, false)),
        (ApprovalLevel::Xyolo, false, (false, false)),
        (ApprovalLevel::Ask, false, (false, false)),
    ];
    for (level, flag, expected) in cases {
        let h = harness(level, flag);
        assert_eq!(
            h.kernel.has_host_access(),
            expected.1,
            "{level} with host_access_at_yolo={flag}"
        );
        assert_eq!(
            seen_by_both_paths(&h).await,
            vec![expected, expected],
            "{level} with host_access_at_yolo={flag}"
        );
    }
}

#[tokio::test]
async fn switching_away_from_yolo_takes_host_access_back() {
    let h = harness(ApprovalLevel::Yolo, true);
    h.kernel
        .policy()
        .reconfigure(|config| config.approval = ApprovalLevel::Strict);
    assert_eq!(
        seen_by_both_paths(&h).await,
        vec![(false, false), (false, false)],
        "strict keeps the workspace sandbox"
    );
}
