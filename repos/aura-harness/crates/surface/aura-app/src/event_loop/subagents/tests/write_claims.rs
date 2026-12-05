//! Write claims: which claims share paths, who waits on whom, and the
//! todo paths a `task` call claims.

use super::super::write_claims::{queued_note, Scope, WriteClaims};
use super::support::*;
use super::*;
use aura_exec_tools::todo::{TodoItem, TodoStatus};

fn paths(paths: &[&str]) -> Scope {
    Scope::of(&paths.iter().map(ToString::to_string).collect::<Vec<_>>())
}

fn todo(id: &str, paths: &[&str]) -> TodoItem {
    TodoItem {
        id: id.to_string(),
        content: format!("do {id}"),
        status: TodoStatus::Pending,
        assignee: None,
        proof: None,
        needs_user: None,
        after: None,
        paths: paths.iter().map(ToString::to_string).collect(),
    }
}

#[test]
fn no_listed_paths_claim_the_whole_workspace() {
    assert_eq!(Scope::of(&[]), Scope::Whole);
    assert_eq!(paths(&["  ", ""]), Scope::Whole);
    assert_eq!(
        paths(&[" src/app.rs ", ""]),
        Scope::Paths(vec!["src/app.rs".to_string()])
    );
}

#[test]
fn claims_on_different_files_are_held_side_by_side() {
    let claims = WriteClaims::default();
    let ws = PathBuf::from("/work");
    let server = claims.queue(ws.clone(), "IMP1", paths(&["crates/server/**"]));
    let docs = claims.queue(ws.clone(), "IMP2", paths(&["docs/guide.md"]));
    assert!(server.take().is_ok());
    assert!(docs.take().is_ok(), "different files share nothing");

    let main = claims.queue(ws.clone(), "IMP3", paths(&["crates/server/src/main.rs"]));
    let busy = main.take().unwrap_err();
    assert_eq!(busy.holder, "IMP1");
    assert!(!busy.whole);
    assert_eq!(
        queued_note(&busy, main.scope()),
        "Queued: IMP1 is editing some of the same files (crates/server/src/main.rs). \
         This agent starts when it finishes."
    );

    let elsewhere = claims.queue(PathBuf::from("/other"), "IMP4", Scope::Whole);
    assert!(elsewhere.take().is_ok(), "another workspace is free");
    drop(server);
    assert!(main.take().is_ok(), "the release frees its files");
}

#[test]
fn a_whole_claim_waits_for_every_claim_and_holds_off_every_other() {
    let claims = WriteClaims::default();
    let ws = PathBuf::from("/work");
    let narrow = claims.queue(ws.clone(), "IMP1", paths(&["src/a.rs"]));
    assert!(narrow.take().is_ok());
    let whole = claims.queue(ws.clone(), "IMP2", Scope::Whole);
    let busy = whole.take().unwrap_err();
    assert!(busy.whole);
    assert_eq!(
        queued_note(&busy, whole.scope()),
        "Queued: IMP1 is editing this workspace. This agent starts when it finishes."
    );

    let later = claims.queue(ws.clone(), "IMP3", paths(&["src/b.rs"]));
    assert_eq!(
        later.take().unwrap_err().holder,
        "IMP2",
        "a narrow claim queued after a whole one waits behind it, so it can't starve"
    );
    drop(narrow);
    assert!(whole.take().is_ok());
    assert!(later.take().is_err());
    drop(whole);
    assert!(later.take().is_ok());
}

#[tokio::test]
async fn a_release_wakes_the_claims_waiting_in_its_workspace() {
    let claims = WriteClaims::default();
    let ws = PathBuf::from("/work");
    let held = claims.queue(ws.clone(), "IMP1", Scope::Whole);
    assert!(held.take().is_ok());
    let waiting = claims.queue(ws, "IMP2", Scope::Whole);
    let mut busy = waiting.take().unwrap_err();
    drop(held);
    tokio::time::timeout(Duration::from_secs(1), busy.released.changed())
        .await
        .expect("woken")
        .unwrap();
    assert!(waiting.take().is_ok());
}

#[test]
fn files_outside_the_claimed_paths_are_named_relative_to_the_workspace() {
    let ws = Path::new("/work");
    let files = [
        "/work/crates/server/src/main.rs".to_string(),
        "/work/Cargo.lock".to_string(),
        "docs/guide.md".to_string(),
    ];
    assert_eq!(
        paths(&["crates/server/**", "docs/*.md"]).outside(&files, ws),
        ["Cargo.lock"]
    );
    assert!(Scope::Whole.outside(&files, ws).is_empty());
}

#[test]
fn a_task_claims_its_own_paths_else_its_todos() {
    let fixture = fixture("unused");
    let parent = lock(&fixture.hub.registry).active().agent_id();
    fixture.hub.note_todos(
        parent,
        &[todo("server", &["crates/server/**"]), todo("plain", &[])],
    );
    let mut request = request(parent, "implement", "do it");
    assert_eq!(fixture.hub.write_scope(&request), Scope::Whole);

    request.todo_id = Some("server".to_string());
    assert_eq!(
        fixture.hub.write_scope(&request),
        paths(&["crates/server/**"])
    );
    request.todo_id = Some("plain".to_string());
    assert_eq!(fixture.hub.write_scope(&request), Scope::Whole);

    request.paths = vec!["src/app.rs".to_string()];
    assert_eq!(
        fixture.hub.write_scope(&request),
        paths(&["src/app.rs"]),
        "the call's own paths come first"
    );

    fixture.hub.note_todos(parent, &[]);
    request.paths.clear();
    request.todo_id = Some("server".to_string());
    assert_eq!(fixture.hub.write_scope(&request), Scope::Whole);
}
