use super::*;
use crate::{Sandbox, ToolConfig};
use aura_core_types::memory::{MemoryAuthor, MemoryBook, MemoryPayload};
use std::sync::Mutex;

/// Memories folded in place, as the kernel's records would fold them.
#[derive(Default)]
struct Book(Mutex<(u64, MemoryBook)>);

impl MemoryKeeper for Book {
    fn memories(&self, _agent: AgentId) -> Result<Vec<Memory>, String> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .1
            .memories
            .values()
            .cloned()
            .collect())
    }

    fn change(&self, agent: AgentId, change: MemoryChange) -> Result<Option<Memory>, String> {
        let mut held = self.0.lock().unwrap();
        held.1.check(&change).map_err(|e| e.to_string())?;
        held.0 += 1;
        let seq = held.0;
        let id = change.ids()[0];
        let payload = MemoryPayload::new(change, MemoryAuthor::Agent { agent }, None, seq);
        held.1.apply(seq, &payload);
        Ok(held.1.memories.get(&id).cloned())
    }
}

struct Tools {
    tools: Vec<Box<dyn Tool>>,
    ctx: ToolContext,
    _dir: tempfile::TempDir,
}

impl Tools {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut ctx = ToolContext::new(Sandbox::new(dir.path()).unwrap(), ToolConfig::default());
        ctx.caller_agent_id = Some(AgentId::new([5; 32]));
        let keeper: Arc<dyn MemoryKeeper> = Arc::new(Book::default());
        Self {
            tools: memory_tools(&keeper),
            ctx,
            _dir: dir,
        }
    }

    async fn call(&self, name: &str, args: serde_json::Value) -> Result<String, ToolError> {
        let tool = self.tools.iter().find(|t| t.name() == name).unwrap();
        let result = tool.execute(&self.ctx, args).await?;
        Ok(String::from_utf8_lossy(&result.stdout).into_owned())
    }
}

#[tokio::test]
async fn remember_edit_recall_and_forget() {
    let tools = Tools::new();
    let said = tools
        .call(
            REMEMBER_TOOL_NAME,
            serde_json::json!({"text": "The API runs on port 8080", "tags": ["api"]}),
        )
        .await
        .unwrap();
    let id = said
        .trim_start_matches("Remembered as ")
        .trim_end_matches('.')
        .to_string();
    tools
        .call(
            REMEMBER_TOOL_NAME,
            serde_json::json!({"text": "Releases are cut on Fridays"}),
        )
        .await
        .unwrap();

    let found = tools
        .call(
            RECALL_TOOL_NAME,
            serde_json::json!({"query": "which port?"}),
        )
        .await
        .unwrap();
    assert_eq!(found, format!("{id} · The API runs on port 8080 [api]"));
    let tagged = tools
        .call(RECALL_TOOL_NAME, serde_json::json!({"tag": "API"}))
        .await
        .unwrap();
    assert!(tagged.contains("8080"));
    let all = tools
        .call(RECALL_TOOL_NAME, serde_json::json!({}))
        .await
        .unwrap();
    assert_eq!(all.lines().count(), 2);

    edit_then_forget(&tools, &id).await;
}

/// Edit the memory `id`, then forget it.
async fn edit_then_forget(tools: &Tools, id: &str) {
    let edited = tools
        .call(
            EDIT_MEMORY_TOOL_NAME,
            serde_json::json!({"id": id, "text": "The API runs on port 9090"}),
        )
        .await
        .unwrap();
    assert!(
        edited.contains("9090") && edited.contains("[api]"),
        "{edited}"
    );
    let forgot = tools
        .call(FORGET_TOOL_NAME, serde_json::json!({"id": id}))
        .await
        .unwrap();
    assert_eq!(forgot, "Forgotten.");
    let none = tools
        .call(RECALL_TOOL_NAME, serde_json::json!({"id": id}))
        .await
        .unwrap();
    assert_eq!(none, "No memories match.");
}

#[tokio::test]
async fn bad_arguments_and_refused_changes_say_why() {
    let tools = Tools::new();
    let no_text = tools
        .call(REMEMBER_TOOL_NAME, serde_json::json!({}))
        .await
        .unwrap_err();
    assert!(no_text.to_string().contains("text"), "{no_text}");
    let bad_id = tools
        .call(FORGET_TOOL_NAME, serde_json::json!({"id": "nope"}))
        .await
        .unwrap_err();
    assert!(bad_id.to_string().contains("not a memory id"), "{bad_id}");
    let missing = MemoryId::generate().to_hex();
    let refused = tools
        .call(FORGET_TOOL_NAME, serde_json::json!({"id": missing}))
        .await
        .unwrap_err();
    assert!(refused.to_string().contains("no memory"), "{refused}");
}

#[test]
fn the_four_tools_are_defined_with_their_names() {
    let names: Vec<String> = memory_tool_definitions()
        .into_iter()
        .map(|d| d.name)
        .collect();
    assert_eq!(names, MEMORY_TOOL_NAMES);
}
