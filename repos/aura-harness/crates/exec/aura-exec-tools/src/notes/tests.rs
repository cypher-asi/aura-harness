use super::*;
use crate::{Sandbox, ToolConfig};
use std::sync::Mutex;

/// A keeper over one note's text, recording what it was asked.
#[derive(Default)]
struct OneNote {
    text: Mutex<String>,
    asked: Mutex<Vec<String>>,
}

impl NoteKeeper for OneNote {
    fn read(&self, _agent: AgentId, note: Option<&str>) -> Result<String, String> {
        self.asked.lock().unwrap().push(format!("read {note:?}"));
        Ok(self.text.lock().unwrap().clone())
    }

    fn search(&self, _agent: AgentId, query: &str) -> Result<String, String> {
        Ok(format!("found {query}"))
    }

    fn edit(&self, _agent: AgentId, op: EditOp) -> Result<String, String> {
        let mut text = self.text.lock().unwrap();
        let edits = aura_core_notes::edit_ops::plan(&text, &op).map_err(|e| e.to_string())?;
        *text = aura_core_notes::apply_edits(&text, &edits).unwrap();
        Ok(format!("{} edit(s)", edits.len()))
    }
}

fn agent() -> AgentId {
    AgentId::new([1; 32])
}

#[test]
fn edit_note_is_offered_only_when_the_note_may_be_edited() {
    let names = |may| -> Vec<String> {
        note_tool_definitions(may)
            .into_iter()
            .map(|d| d.name)
            .collect()
    };
    assert_eq!(names(false), [READ_NOTE_TOOL_NAME, SEARCH_NOTES_TOOL_NAME]);
    assert_eq!(names(true), NOTE_TOOL_NAMES);
}

#[test]
fn calls_reach_the_keeper_with_their_arguments() {
    let keeper = OneNote::default();
    *keeper.text.lock().unwrap() = "- a\n- b\n".into();
    let args = serde_json::json!({"command": "str_replace", "old_str": "- b", "new_str": "- B"});
    assert_eq!(
        call(&keeper, agent(), EDIT_NOTE_TOOL_NAME, &args).unwrap(),
        "1 edit(s)"
    );
    assert_eq!(*keeper.text.lock().unwrap(), "- a\n- B\n");
    let read = call(
        &keeper,
        agent(),
        READ_NOTE_TOOL_NAME,
        &serde_json::json!({"note": "r:x.md"}),
    );
    assert_eq!(read.unwrap(), "- a\n- B\n");
    assert_eq!(keeper.asked.lock().unwrap()[0], "read Some(\"r:x.md\")");
}

#[test]
fn bad_arguments_and_refusals_go_back_to_the_model() {
    let keeper = OneNote::default();
    let missing = serde_json::json!({"command": "str_replace", "old_str": "nope", "new_str": ""});
    assert!(call(&keeper, agent(), EDIT_NOTE_TOOL_NAME, &missing)
        .unwrap_err()
        .contains("not found"));
    assert!(call(
        &keeper,
        agent(),
        EDIT_NOTE_TOOL_NAME,
        &serde_json::json!({"command": "delete"})
    )
    .is_err());
    assert!(call(
        &keeper,
        agent(),
        SEARCH_NOTES_TOOL_NAME,
        &serde_json::json!({})
    )
    .is_err());
}

#[tokio::test]
async fn the_tool_runs_for_its_calling_agent() {
    let keeper: Arc<dyn NoteKeeper> = Arc::new(OneNote::default());
    let tools = note_tools(&keeper);
    let search = tools
        .iter()
        .find(|t| t.name() == SEARCH_NOTES_TOOL_NAME)
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut ctx = ToolContext::new(Sandbox::new(dir.path()).unwrap(), ToolConfig::default());
    let args = serde_json::json!({"query": "plan"});
    assert!(
        search.execute(&ctx, args.clone()).await.is_err(),
        "no agent"
    );
    ctx.caller_agent_id = Some(agent());
    let result = search.execute(&ctx, args).await.unwrap();
    assert_eq!(String::from_utf8_lossy(&result.stdout), "found plan");
}
