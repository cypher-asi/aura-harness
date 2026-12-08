use super::*;
use crate::headless::ScopedTools;
use aura_agent::{AgentToolExecutor, KernelToolGateway, ToolCallInfo};
use aura_exec_tools::{Tool, ToolContext, ToolError};
use aura_model::ToolDefinition;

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

#[tokio::test]
async fn xyolo_kernel_is_single_owner_and_does_not_override_denials() {
    let dirs = dirs();
    let handlers: Vec<Box<dyn Tool>> = vec![
        Box::new(Marker("xyolo_read_file")),
        Box::new(Marker("read_file")),
    ];
    let defs = handlers.iter().map(|t| t.definition()).collect::<Vec<_>>();
    let mut filter = ToolFilter::new(&[], &["read_file".into()]);
    filter.restrict_to(&defs);
    let provider = Arc::new(Recording {
        inner: MockProvider::simple_response("unused"),
        requests: Requests::default(),
    });
    let permissions = crate::headless::permissions(aura_core_modes::AgentMode::Agent, None);
    let (mut setup, _) = hub_setup(&dirs, provider, &filter, permissions, GateBase::default());
    let owner = setup.registry.headless().unwrap().agent_id();
    let scope = ScopedTools::bind(
        owner,
        dirs.workspace.path().canonicalize().unwrap(),
        handlers,
    );
    let harness = crate::harness::build_hub_with_scope(setup, Some(scope));
    let factory = &harness.hub.factory;
    assert!(factory.service_kernel(AgentId::generate()).is_err());
    let kernel = factory.service_kernel(owner).unwrap();
    assert!(factory.service_kernel(owner).is_err());
    let gateway = KernelToolGateway::new(Arc::new(kernel));
    for (name, denied) in [
        ("xyolo_read_file", false),
        ("read_file", true),
        ("run_command", true),
        ("invented", true),
    ] {
        let result = gateway
            .execute(&[ToolCallInfo {
                id: name.into(),
                name: name.into(),
                input: json!({}),
            }])
            .await;
        assert_eq!(result[0].is_error, denied, "{name}: {}", result[0].content);
        if !denied {
            assert_eq!(result[0].content, "marker");
        }
    }
}
