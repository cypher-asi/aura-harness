//! Which claims share paths and who waits on whom.

use std::path::{Path, PathBuf};
use std::time::Duration;

use aura_core_types::AgentId;

use super::{Scope, WriteClaims};

fn paths(paths: &[&str]) -> Scope {
    Scope::of(&paths.iter().map(ToString::to_string).collect::<Vec<_>>())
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
    let one = AgentId::generate();
    let server = claims.queue(ws.clone(), one, "IMP1", paths(&["crates/server/**"]));
    let docs = claims.queue(
        ws.clone(),
        AgentId::generate(),
        "IMP2",
        paths(&["docs/a.md"]),
    );
    assert!(server.take().is_ok());
    assert!(docs.take().is_ok(), "different files share nothing");
    assert!(claims.held_by_any(&[one]));

    let main = claims.queue(
        ws.clone(),
        AgentId::generate(),
        "IMP3",
        paths(&["crates/server/src/main.rs"]),
    );
    let busy = main.take().unwrap_err();
    assert_eq!(busy.holder, "IMP1");
    assert!(!busy.whole);

    let elsewhere = claims.queue(
        PathBuf::from("/other"),
        AgentId::generate(),
        "IMP4",
        Scope::Whole,
    );
    assert!(elsewhere.take().is_ok(), "another workspace is free");
    drop(server);
    assert!(!claims.held_by_any(&[one]));
    assert!(main.take().is_ok(), "the release frees its files");
}

#[test]
fn a_whole_claim_waits_for_every_claim_and_holds_off_every_other() {
    let claims = WriteClaims::default();
    let ws = PathBuf::from("/work");
    let narrow = claims.queue(
        ws.clone(),
        AgentId::generate(),
        "IMP1",
        paths(&["src/a.rs"]),
    );
    assert!(narrow.take().is_ok());
    let whole = claims.queue(ws.clone(), AgentId::generate(), "IMP2", Scope::Whole);
    assert!(whole.take().unwrap_err().whole);

    let later = claims.queue(
        ws.clone(),
        AgentId::generate(),
        "IMP3",
        paths(&["src/b.rs"]),
    );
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
    let held = claims.queue(ws.clone(), AgentId::generate(), "IMP1", Scope::Whole);
    assert!(held.take().is_ok());
    let waiting = claims.queue(ws, AgentId::generate(), "IMP2", Scope::Whole);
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
