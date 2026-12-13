use super::*;
use crate::events::ToolData;

fn send(app: &mut App, member: &str, command: UiCommand) {
    app.process_command(UiCommand::ForAgent {
        agent_id: member.into(),
        command: Box::new(command),
    });
}
fn begin(app: &mut App, member: &str, name: &str) {
    send(
        app,
        member,
        UiCommand::ShowTool(ToolData {
            id: "call".into(),
            name: name.into(),
            args: String::new(),
        }),
    );
}
fn finish(app: &mut App, member: &str, result: &str, success: bool) {
    send(
        app,
        member,
        UiCommand::CompleteTool {
            id: "call".into(),
            result: result.into(),
            success,
        },
    );
}

#[test]
fn offscreen_pod_lasts_between_turns_but_not_after_stop() {
    let (mut app, _) = super::super::tests::app();
    begin(&mut app, "bb", "runpod_create_pod");
    begin(&mut app, "aa", "runpod_list_pods");
    finish(
        &mut app,
        "aa",
        r#"{"pods":[{"id":"p","status":"RUNNING"}]}"#,
        true,
    );
    assert_eq!(app.runpod_label("aa"), None);
    assert_eq!(app.runpod_label("bb"), None);
    finish(&mut app, "bb", r#"{"pod":{"id":"p","gpu":"A40"}}"#, true);
    send(&mut app, "bb", UiCommand::Complete);
    begin(&mut app, "bb", "run_command");
    finish(&mut app, "bb", "Blender development", true);
    assert_eq!(app.runpod_label("bb").as_deref(), Some("RunPod · A40"));
    let stop = r#"{"action":"stop","pod":{"id":"p","status":"RUNNING"}}"#;
    begin(&mut app, "aa", "runpod_pod_action");
    finish(&mut app, "aa", stop, false);
    assert!(app.runpod_label("bb").is_some());
    begin(&mut app, "aa", "runpod_pod_action");
    finish(&mut app, "aa", stop, true);
    assert_eq!(app.runpod_label("bb"), None);
}

#[test]
fn inventory_refreshes_only_claimed_pods_and_releases_are_independent() {
    let mut app = App::new();
    app.record_runpod(
        "a",
        "runpod_pod_action",
        r#"{"action":"start","pod":{"id":"x"}}"#,
    );
    assert_eq!(app.runpod_label("a").as_deref(), Some("RunPod"));
    app.record_runpod("a", "runpod_create_pod", r#"{"pod":{"id":"y"}}"#);
    app.record_runpod(
        "b",
        "runpod_list_pods",
        r#"{"pods":[{"id":"x","gpu":"A40"},{"id":"z","gpu":"L4"}]}"#,
    );
    assert_eq!(app.runpod_label("b"), None);
    assert_eq!(app.runpod_label("a").as_deref(), Some("RunPod · A40"));
    app.record_runpod("a", "runpod_terminate_pod", r#"{"terminated":"x"}"#);
    assert_eq!(app.runpod_label("a").as_deref(), Some("RunPod"));
    app.record_runpod("b", "runpod_get_pod", r#"{"id":"y","status":"EXITED"}"#);
    assert_eq!(app.runpod_label("a"), None);
}
