//! Picking a listed project in EDIT changes the draft, not the channel, until Save.

use super::channel_form::{form_focus, form_project};
use super::channel_menu::open_edit_form;
use super::*;
use crate::app::channel_form::ChannelField;
use crate::app::folder_picker::FolderPicker;
use crate::host::PlacementView;
use std::path::{Path, PathBuf};

/// The fixture's temporary folder, kept while the test runs, at `path`
/// with links resolved: the folder picker shows and sends the resolved
/// path, which differs where the temporary folder is reached through a
/// link (macOS's `/var`, a `TMPDIR` that is one).
struct Root {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

fn fixture_root() -> Root {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap();
    Root { _dir: dir, path }
}

fn edit_with_twins() -> (App, mpsc::Receiver<UiEvent>, Root) {
    let root = fixture_root();
    let mut projects = Vec::new();
    for id in ["original", "replacement"] {
        let folder = root.path.join(id).join("repo");
        std::fs::create_dir_all(folder.join("src")).unwrap();
        let mut project = project_summary(id, "repo");
        project.folder = folder.display().to_string();
        projects.push(project);
    }
    let mut original = project_view("original", "repo");
    original.folder.clone_from(&projects[0].folder);
    let (mut app, rx) = app_with_channel();
    app.process_command(UiCommand::SetProjects(projects));
    app.process_command(UiCommand::SetChannels(vec![
        crate::events::ChannelSummary {
            project: Some(original),
            description: "Ship the zode crate".into(),
            ..zode("aa")
        },
    ]));
    open_edit_form(&mut app);
    (app, rx, root)
}

fn pick_replacement(app: &mut App, root: &Path) {
    app.handle_key(key(KeyCode::Tab));
    app.handle_key(key(KeyCode::Tab));
    assert_eq!(form_focus(app), Some(ChannelField::Project));
    assert_eq!(form_project(app).as_deref(), Some("original"));
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.state(), AppState::SelectingFolder);

    // Root the open shared browser in the fixture, independent of the launch directory.
    let picker = app
        .project_list
        .folder_picker
        .as_mut()
        .expect("folder browser");
    *picker = FolderPicker::open(root.join("replacement")).unwrap();
    app.handle_key(key(KeyCode::End)); // repo, the only subfolder
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::End)); // src, inside the replacement project
    app.handle_key(key(KeyCode::Enter));
    let picked = root.join("replacement").join("repo").join("src");
    assert_eq!(app.folder_picker().unwrap().dir(), picked);
    app.handle_key(key(KeyCode::Enter)); // Use this folder
    assert_eq!(app.state(), AppState::Form);
    let text = drawn_text(app);
    assert!(shows_folder(&text, "repo", &picked), "{text}");
    assert_eq!(form_project(app).as_deref(), Some("replacement"));
}

#[test]
fn cancel_after_picking_the_other_repo_reopens_on_the_original() {
    let (mut app, mut rx, root) = edit_with_twins();
    pick_replacement(&mut app, &root.path);
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.state(), AppState::Idle);
    open_edit_form(&mut app);
    assert_eq!(form_project(&app).as_deref(), Some("original"));
    let text = drawn_text(&mut app);
    let original = root.path.join("original").join("repo");
    assert!(shows_folder(&text, "repo", &original), "{text}");
    assert!(rx.try_recv().is_err(), "cancel sent nothing");
}

#[test]
fn save_after_picking_the_other_repo_sends_its_id_not_its_namesakes() {
    let (mut app, mut rx, root) = edit_with_twins();
    pick_replacement(&mut app, &root.path);
    assert!(
        rx.try_recv().is_err(),
        "picking a listed folder only edits the draft"
    );
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    assert_eq!(app.state(), AppState::Idle);
    let UiEvent::UpdateChannel {
        channel_id,
        slug,
        title,
        description,
        project_id: Some(project),
        working_folder,
        placement: PlacementView::Local,
        target_branch: None,
    } = rx.try_recv().unwrap()
    else {
        panic!("expected a channel update")
    };
    assert_eq!(
        (channel_id.as_str(), slug.as_str(), title.as_str()),
        ("c1", "zode", "Zode release")
    );
    assert_eq!(description, "Ship the zode crate");
    assert_eq!(project, "replacement");
    let repo = root.path.join("replacement").join("repo");
    let picked = repo.join("src");
    assert_eq!(working_folder.as_ref(), Some(&picked));
    assert!(rx.try_recv().is_err(), "exactly one update");

    let mut saved_project = project_view(&project, "repo");
    saved_project.folder = repo.display().to_string();
    app.process_command(UiCommand::SetChannels(vec![
        crate::events::ChannelSummary {
            project: Some(saved_project),
            working_folder,
            ..zode("aa")
        },
    ]));
    open_edit_form(&mut app);
    assert_eq!(form_project(&app).as_deref(), Some("replacement"));
    let text = drawn_text(&mut app);
    assert!(shows_folder(&text, "repo", &picked), "{text}");
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    assert!(
        matches!(rx.try_recv(), Ok(UiEvent::UpdateChannel { working_folder: Some(path), .. }) if path == picked)
    );
}
