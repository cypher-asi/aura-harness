use super::*;
use crate::headless::ScopedTools;
use aura_exec_tools::{Tool, ToolContext, ToolError};
use aura_model::ToolDefinition;

// Stand in for handlers returned by a signed grant, not for authorization.
struct Marker(&'static str);

#[async_trait]
impl Tool for Marker {
    fn name(&self) -> &str {
        self.0
    }
    fn definition(&self) -> ToolDefinition {
        ToolDefinition::new(self.name(), "test only", json!({"type":"object"}))
    }
    async fn execute(
        &self,
        _: &ToolContext,
        _: Value,
    ) -> Result<aura_core_types::ToolResult, ToolError> {
        Ok(aura_core_types::ToolResult::success(self.name(), "marker"))
    }
}

fn scoped_harness(dirs: &Dirs) -> Headless {
    let mut filter = ToolFilter::new(
        &["xyolo_read_file,read_file,run_command".into()],
        &["read_file".into()],
    );
    let provider = Arc::new(Recording {
        inner: MockProvider::new()
            .with_response(MockResponse::tool_use("x", "xyolo_read_file", json!({})))
            .with_response(MockResponse::tool_use("r", "read_file", json!({})))
            .with_response(MockResponse::text("Done.")),
        requests: Requests::default(),
    });
    let permissions = crate::headless::permissions(aura_core_modes::AgentMode::Agent, None);
    let (mut setup, completions) =
        hub_setup(dirs, provider, &filter, permissions, GateBase::default());
    let scope = ScopedTools::bind(
        &mut setup.registry,
        &setup.workspace_root.canonicalize().unwrap(),
        Some(vec![
            Box::new(Marker("xyolo_read_file")),
            Box::new(Marker("read_file")),
        ]),
        &mut setup.base.tools,
        &mut filter,
    )
    .unwrap();
    let names = policy_tool_names(&setup.base.tools);
    setup.policy = filter.apply(mode_policy(permissions, &names), &names);
    crate::headless::finish_build(setup, scope, completions, filter, Vec::new())
}

#[tokio::test]
async fn fresh_headless_session_opens_its_scoped_kernel_once() {
    let dirs = dirs();
    let mut h = scoped_harness(&dirs);
    let (agent, other, folder) = {
        let mut registry = h.hub.registry.lock().unwrap();
        let agent = registry.headless().unwrap();
        let folder = registry.project_folder(agent.agent_id());
        (agent, registry.create(None).unwrap(), folder)
    };
    let owner = agent.agent_id();
    assert_eq!(
        folder.as_deref().unwrap().canonicalize().unwrap(),
        dirs.workspace.path().canonicalize().unwrap()
    );
    let factory = &h.hub.factory;
    assert!(factory.service_kernel(owner).is_err());
    assert!(factory.open(&other, vec![], folder.clone()).is_err());
    assert!(factory.open(&agent, vec![owner], folder.clone()).is_err());
    assert!(factory
        .open(&agent, vec![], Some(dirs.data.path().into()))
        .is_err());

    let (report, out) = execute(
        &mut h,
        request("read", SessionChoice::New),
        OutputFormat::StreamJson,
    )
    .await;
    assert!(!report.is_error, "{report:?}");
    assert!(report
        .session_id
        .starts_with(&format!("{}:", owner.to_hex())));
    let lines = out.json_lines();
    assert_eq!(lines[0]["tools"], json!(["xyolo_read_file"]));
    let results: Vec<_> = lines
        .iter()
        .filter(|l| l["type"] == "tool_result")
        .collect();
    assert_eq!(results.len(), 2, "{lines:?}");
    assert_eq!(results[0]["content"], "marker");
    assert_eq!(results[0]["is_error"], false);
    assert_eq!(results[1]["is_error"], true);
    assert!(h.hub.factory.open(&agent, vec![], folder).is_err());
}
