//! What a file link's path means when it is not the path from the
//! workspace's root: a path from a project of `repos/`, the end of a
//! file's path, several files, or none.

use super::*;
use crate::app::context_menu::MenuTarget;
use crate::app::dropdown::DropdownKind;
use crate::events::{AgentSummary, ProjectSummary};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// The file the user clicked a shortened path to.
const LIB: &str = "repos/aura-harness/crates/ui/aura-ui-terminal/src/lib.rs";

/// A folder holding `files`, each a line long.
fn folder(files: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for file in files {
        let path = dir.path().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "line 1\nline 2\nline 3\n").unwrap();
    }
    dir
}

/// An app whose agent works in a workspace holding `files`.
fn local(files: &[&str]) -> (tempfile::TempDir, App) {
    let dir = folder(files);
    let mut app = App::new();
    app.process_command(UiCommand::SetSandboxRoot(dir.path().to_path_buf()));
    (dir, app)
}

/// The rows of the menu of a link's files, when it is open.
fn offered(app: &App) -> Option<Vec<String>> {
    let menu = app.context_menu()?;
    assert_eq!(menu.target, MenuTarget::Dropdown(DropdownKind::FileMatch));
    let rows = menu.dropdown.as_ref()?.rows().into_iter();
    Some(rows.map(|row| row.label).collect())
}

fn notice(app: &App) -> Option<String> {
    app.notification().map(|(text, _)| text.clone())
}

#[test]
fn a_path_from_a_crates_folder_opens_the_file_it_ends_once_listed() {
    let (_dir, mut app) = local(&[LIB, "repos/aura-harness/crates/ui/aura-ui/src/lib.rs"]);
    app.open_file_link(&target("aura-ui-terminal/src/lib.rs", Some(2)));
    assert!(app.finding_file(), "waits for the list of files");
    assert!(app.chat_animating(), "so the front end ticks soon");
    assert!(app.detail_view().is_none());
    app.settle_file_lookup();
    assert!(!app.finding_file());
    assert_eq!(file_shown(&app), Some((LIB.into(), 1)));
}

#[test]
fn a_path_from_a_project_opens_at_once_without_a_listing() {
    let (_dir, mut app) = local(&[LIB]);
    app.open_file_link(&target("crates/ui/aura-ui-terminal/src/lib.rs", None));
    assert!(!app.finding_file(), "found without listing the files");
    assert_eq!(file_shown(&app), Some((LIB.into(), 0)));
}

#[test]
fn a_path_matches_whole_segments_only() {
    let (_dir, mut app) = local(&[LIB]);
    app.open_file_link(&target("ui-terminal/src/lib.rs", None));
    app.settle_file_lookup();
    assert!(app.detail_view().is_none());
    assert_eq!(
        notice(&app).as_deref(),
        Some("No file ui-terminal/src/lib.rs in this agent's workspace")
    );
}

#[test]
fn a_path_several_files_end_with_offers_them_and_opens_the_pick() {
    let (_dir, mut app) = local(&["repos/a/crates/y/src/lib.rs", "repos/a/crates/x/src/lib.rs"]);
    app.open_file_link(&target("src/lib.rs", Some(3)));
    app.settle_file_lookup();
    assert!(app.detail_view().is_none(), "nothing opens before a pick");
    assert_eq!(
        offered(&app),
        Some(vec![
            "repos/a/crates/x/src/lib.rs".to_string(),
            "repos/a/crates/y/src/lib.rs".to_string(),
        ])
    );
    app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(app.context_menu().is_none());
    assert_eq!(
        file_shown(&app),
        Some(("repos/a/crates/y/src/lib.rs".into(), 2))
    );
}

#[test]
fn a_path_under_several_projects_offers_them_at_once() {
    let (_dir, mut app) = local(&["repos/p/src/b.rs", "repos/q/src/b.rs"]);
    app.open_file_link(&target("src/b.rs", None));
    assert!(!app.finding_file());
    assert_eq!(
        offered(&app),
        Some(vec!["repos/p/src/b.rs".into(), "repos/q/src/b.rs".into()])
    );
}

#[test]
fn a_menu_lists_twelve_files_and_says_how_many_matched() {
    let files: Vec<String> = (0..14).map(|n| format!("d{n:02}/m.rs")).collect();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let (_dir, mut app) = local(&files);
    app.open_file_link(&target("m.rs", None));
    app.settle_file_lookup();
    let rows = offered(&app).expect("offered");
    assert_eq!(rows.len(), 12);
    assert_eq!(rows.first().map(String::as_str), Some("d00/m.rs"));
    assert_eq!(
        notice(&app).as_deref(),
        Some("14 files match m.rs; the first 12 are listed")
    );
}

#[test]
fn a_path_no_file_ends_with_says_so_once_listed() {
    let (_dir, mut app) = local(&[LIB]);
    app.open_file_link(&target("nope/zzz.rs", None));
    assert_eq!(notice(&app), None, "not before the list is read");
    app.settle_file_lookup();
    assert!(app.detail_view().is_none());
    assert_eq!(
        notice(&app).as_deref(),
        Some("No file nope/zzz.rs in this agent's workspace")
    );
}

#[test]
fn a_wait_for_an_agent_gone_from_screen_opens_nothing() {
    let (_dir, mut app) = local(&[LIB]);
    let other = folder(&["x.rs"]);
    app.open_file_link(&target("aura-ui-terminal/src/lib.rs", None));
    app.process_command(UiCommand::SetSandboxRoot(other.path().to_path_buf()));
    app.settle_file_lookup();
    assert!(app.detail_view().is_none());
    assert!(!app.finding_file());
    assert_eq!(notice(&app), None);
}

/// A cloud agent `aa` of project `p1`, whose folder here is `folder`
/// when given, with the app's requests to the session.
fn cloud(folder: Option<&Path>) -> (App, mpsc::Receiver<UiEvent>) {
    let (tx, rx) = mpsc::channel(16);
    let mut app = App::new();
    app.link.event_tx = Some(tx);
    app.active_agent_id = "aa".into();
    app.agents = vec![AgentSummary {
        id: "aa".into(),
        project_id: Some("p1".into()),
        ..AgentSummary::default()
    }];
    if let Some(folder) = folder {
        app.project_list.projects = vec![ProjectSummary {
            id: "p1".into(),
            folder: folder.display().to_string(),
            ..ProjectSummary::default()
        }];
    }
    app.process_command(UiCommand::SetSandboxRemote("/workspace".into()));
    (app, rx)
}

#[test]
fn a_cloud_agent_s_path_is_found_in_its_project_here_and_asked_of_the_machine() {
    let dir = folder(&[LIB]);
    let (mut app, mut rx) = cloud(Some(dir.path()));
    reads(&mut rx);
    app.open_file_link(&target("crates/ui/aura-ui-terminal/src/lib.rs", None));
    assert_eq!(read_paths(&mut rx), [LIB], "found under a project here");

    // A short path is asked as written; when the machine has no such
    // file, the end of a path is matched against the files here.
    app.open_file_link(&target("aura-ui-terminal/src/lib.rs", None));
    assert_eq!(read_paths(&mut rx), ["aura-ui-terminal/src/lib.rs"]);
    answer(
        &mut app,
        "aa",
        "aura-ui-terminal/src/lib.rs",
        Err("not found"),
    );
    app.settle_file_lookup();
    assert_eq!(read_paths(&mut rx), [LIB]);
    answer(&mut app, "aa", LIB, Ok("pub mod app;"));
    assert_eq!(file_shown(&app), Some((LIB.into(), 0)));
}

#[test]
fn a_cloud_agent_with_no_folder_here_asks_for_the_path_as_written() {
    let (mut app, mut rx) = cloud(None);
    reads(&mut rx);
    app.open_file_link(&target("aura-ui-terminal/src/lib.rs", None));
    assert!(!app.finding_file());
    assert_eq!(read_paths(&mut rx), ["aura-ui-terminal/src/lib.rs"]);
    answer(
        &mut app,
        "aa",
        "aura-ui-terminal/src/lib.rs",
        Err("no such file\nat /workspace"),
    );
    assert!(app.detail_view().is_none(), "the reading view closes");
    assert_eq!(
        notice(&app).as_deref(),
        Some("No file aura-ui-terminal/src/lib.rs in this agent's cloud machine (no such file)")
    );
}
