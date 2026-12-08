use super::*;
use serde_json::{json, Value};
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};
use tempfile::TempDir;

struct Fixture {
    parent: TempDir,
    workspace: PathBuf,
    exchange: PathBuf,
}

impl Fixture {
    fn new() -> std::io::Result<Self> {
        let parent = tempfile::tempdir()?;
        let exchange = parent.path().join("aura-xyolo");
        let workspace = parent.path().join("workspace");
        fs::create_dir(&exchange)?;
        fs::create_dir(&workspace)?;
        for path in [parent.path(), &exchange] {
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        }
        Ok(Self {
            parent,
            workspace,
            exchange,
        })
    }
}

struct DummyTool;

#[async_trait::async_trait]
impl Tool for DummyTool {
    fn name(&self) -> &str {
        "dummy"
    }

    fn definition(&self) -> ToolDefinition {
        ToolDefinition::new(self.name(), "Test routing", json!({"type":"object"}))
    }

    async fn execute(
        &self,
        _: &ToolContext,
        _: Value,
    ) -> Result<aura_core_types::ToolResult, aura_exec_tools::ToolError> {
        Ok(aura_core_types::ToolResult::success(
            self.name(),
            "dummy reply",
        ))
    }
}

async fn call(executor: &ScopedExecutor, name: &str, input: Value) -> ToolCallResult {
    executor
        .dispatch(&ToolCallInfo {
            id: "fixture".into(),
            name: name.into(),
            input,
        })
        .await
}

#[tokio::test]
async fn xyolo_has_no_fallback_dispatch() {
    let f = Fixture::new().unwrap();
    let exec = ScopedExecutor {
        context: ToolContext::new(
            Sandbox::new(f.workspace.clone()).unwrap(),
            ToolConfig::default(),
        ),
        tools: vec![Box::new(DummyTool)],
    };
    let names: Vec<_> = exec.definitions().into_iter().map(|def| def.name).collect();
    assert_eq!(names, ["dummy"]);
    let reply = call(&exec, "dummy", json!({})).await;
    assert!(!reply.is_error);
    assert_eq!(reply.content, "dummy reply");
    for tool in [
        "read_file",
        "xyolo_create_file",
        "run_command",
        "task",
        "assign",
        "xyolo_acquire",
        "web_fetch",
    ] {
        assert!(call(&exec, tool, json!({})).await.is_error);
    }
}

#[test]
fn xyolo_rejects_overlapping_roots() {
    let f = Fixture::new().unwrap();
    let child = f.exchange.join("child");
    fs::create_dir(&child).unwrap();
    let alias = f.workspace.join("alias");
    std::os::unix::fs::symlink(&child, &alias).unwrap();
    for workspace in [f.parent.path(), &f.exchange, &child, &alias] {
        assert!(ScopedExecutor::workspace_sandbox(&f.exchange, workspace).is_err());
    }
}

#[test]
fn xyolo_rejects_incompatible_session_settings() {
    let mut args = HeadlessOptions::default();
    assert!(validate(&args, AgentMode::Plan).is_err());
    assert!(validate(&args, AgentMode::Ask).is_err());
    assert!(validate(&args, AgentMode::Debug).is_err());
    args.resume = Some("existing".into());
    assert!(validate(&args, AgentMode::Agent).is_err());
    args.resume = None;
    args.continue_session = true;
    assert!(validate(&args, AgentMode::Agent).is_err());
}
