//! A plan's phases: written from `create_plan`'s todos, kept while the
//! plan is built, and absent from plans without them.

use super::*;
use crate::sandbox::Sandbox;
use crate::tool::Tool;
use serde_json::json;
use tempfile::TempDir;

/// A plan written with `todos`, in a sandbox of its own: the sandbox, its
/// folder, and the plan's path.
fn planned(todos: &serde_json::Value) -> (Sandbox, TempDir, String) {
    let dir = TempDir::new().unwrap();
    let sandbox = Sandbox::new(dir.path()).unwrap();
    let args = json!({"name": "Phased", "overview": "O", "plan": "Body.", "todos": todos});
    let result = create_plan(&sandbox, &args).unwrap();
    let output = String::from_utf8_lossy(&result.stdout).to_string();
    let path = plan_path_from_output(&output).unwrap().to_string();
    (sandbox, dir, path)
}

fn phases(plan: &PlanFile) -> Vec<Option<&str>> {
    (plan.meta.todos.iter())
        .map(|t| t.phase.as_deref())
        .collect()
}

#[test]
fn create_plan_writes_each_todos_phase_and_a_blank_one_is_none() {
    let todos = json!([
        {"id": "a", "content": "Schema", "phase": " Phase 1: Storage "},
        {"id": "b", "content": "Wire", "phase": "  "},
        {"id": "c", "content": "Ship"}
    ]);
    let (_sandbox, dir, path) = planned(&todos);
    let text = fs::read_to_string(dir.path().join(&path)).unwrap();
    assert!(text.contains("phase: 'Phase 1: Storage'"), "{text}");
    let plan = PlanFile::parse(&text).unwrap();
    assert_eq!(phases(&plan), [Some("Phase 1: Storage"), None, None]);
}

#[test]
fn a_plan_without_phases_writes_no_phase_key() {
    let (_sandbox, dir, path) = planned(&json!([{"id": "a", "content": "One"}]));
    let text = fs::read_to_string(dir.path().join(&path)).unwrap();
    assert!(!text.contains("phase"), "{text}");
}

#[test]
fn a_rewrite_writes_the_phases_it_is_given() {
    let todos = json!([{"id": "a", "content": "One", "phase": "Phase 1"}]);
    let (sandbox, dir, path) = planned(&todos);
    let args = json!({
        "name": "Phased", "overview": "O", "plan": "Body.", "path": path,
        "todos": [
            {"id": "a", "content": "One", "phase": "Phase 1"},
            {"id": "b", "content": "Two", "phase": "Phase 2"}
        ]
    });
    create_plan(&sandbox, &args).unwrap();
    let plan = PlanFile::load(&dir.path().join(&path)).unwrap();
    assert_eq!(phases(&plan), [Some("Phase 1"), Some("Phase 2")]);
}

#[test]
fn building_the_plan_keeps_its_phases() {
    let todos = json!([
        {"id": "a", "content": "One", "phase": "Phase 1"},
        {"id": "b", "content": "Two", "phase": "Phase 2"}
    ]);
    let (_sandbox, dir, path) = planned(&todos);
    let file = dir.path().join(&path);
    let mut items = todo_items(&PlanFile::load(&file).unwrap());
    items[0].status = TodoStatus::Completed;
    assert!(sync_todo_list(&file, &items).unwrap());
    let plan = PlanFile::load(&file).unwrap();
    assert_eq!(phases(&plan), [Some("Phase 1"), Some("Phase 2")]);
    assert_eq!(plan.progress(), (1, 2));
}

#[test]
fn the_tools_schema_offers_a_phase_on_each_todo() {
    let schema = CreatePlanTool.definition().input_schema;
    let todo = &schema["properties"]["todos"]["items"];
    assert_eq!(todo["properties"]["phase"]["type"], "string");
    let required = todo["required"].as_array().unwrap();
    assert!(!required.iter().any(|key| key == "phase"), "optional");
}
