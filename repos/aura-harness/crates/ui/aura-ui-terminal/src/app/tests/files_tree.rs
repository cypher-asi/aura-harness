//! The FILES tab across agent switches: an agent shown for the first
//! time shows its project's tree at once and moves it to its own
//! checkout when its root comes; another project's agent waits for its
//! own, blank, then says it is loading; none says it is empty before it
//! is read.

use super::*;
use crate::app::run_log::LOADING_DELAY;
use std::fs;
use std::path::Path;

/// Agents `aa` and `bb` of project `p1`, `cc` of `p2` and `dd` of none,
/// `aa` on screen.
fn app_with_projects() -> App {
    let (tx, _rx) = mpsc::channel(64);
    let mut app = App::new().with_event_sender(tx);
    let of = |id: &str, project: Option<&str>| crate::events::AgentSummary {
        project_id: project.map(str::to_string),
        ..agent(id, id)
    };
    app.process_command(UiCommand::SetAgents(vec![
        of("aa", Some("p1")),
        of("bb", Some("p1")),
        of("cc", Some("p2")),
        of("dd", None),
    ]));
    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    app
}

/// A checkout with `src/main.rs`, `src/lib.rs` and `README.md`, plus
/// `extra` in its `src`.
fn checkout(extra: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("src")).unwrap();
    for file in ["src/main.rs", "src/lib.rs", "README.md"] {
        fs::write(dir.path().join(file), "").unwrap();
    }
    fs::write(dir.path().join("src").join(extra), "").unwrap();
    dir
}

fn names(app: &App) -> Vec<String> {
    (app.sandbox.rows().iter())
        .map(|r| format!("{}{}", "  ".repeat(r.depth), r.name))
        .collect()
}

fn highlighted(app: &App) -> &Path {
    &app.sandbox.rows()[app.sandbox.selected()].path
}

/// `aa` showing `dir` with `src` open, `main.rs` lit and the tree
/// scrolled a row.
fn show_open_tree(app: &mut App, dir: &Path) {
    app.process_command(UiCommand::SetSandboxRoot(dir.to_path_buf()));
    app.sandbox.toggle_selected();
    app.sandbox.select(3);
    app.side.sandbox_scroll = 1;
    assert_eq!(highlighted(app), dir.join("src/main.rs"));
}

#[test]
fn an_agent_of_the_same_project_shows_its_tree_at_once_then_its_own_files() {
    let mut app = app_with_projects();
    let (a, b) = (checkout("a.rs"), checkout("b.rs"));
    show_open_tree(&mut app, a.path());
    let shown = names(&app);

    app.process_command(UiCommand::SetActiveAgent("bb".to_string()));
    assert_eq!(names(&app), shown, "the project's tree, before any root");
    assert!(app.sandbox.is_stand_in());
    assert_eq!(app.side.sandbox_scroll, 1, "its scroll too");

    app.process_command(UiCommand::SetSandboxRoot(b.path().to_path_buf()));
    assert!(!app.sandbox.is_stand_in());
    assert_eq!(
        names(&app),
        ["src", "  b.rs", "  lib.rs", "  main.rs", "README.md"],
        "its own files, src still open"
    );
    assert_eq!(highlighted(&app), b.path().join("src/main.rs"));
    assert_eq!(app.side.sandbox_scroll, 1);
}

#[test]
fn going_back_shows_the_agents_own_tree_not_a_borrowed_one() {
    let mut app = app_with_projects();
    let (a, b) = (checkout("a.rs"), checkout("b.rs"));
    show_open_tree(&mut app, a.path());
    app.process_command(UiCommand::SetActiveAgent("bb".to_string()));
    app.process_command(UiCommand::SetSandboxRoot(b.path().to_path_buf()));
    app.sandbox.select(0);
    app.sandbox.toggle_selected();
    assert_eq!(names(&app), ["src", "README.md"], "bb folds src");

    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    assert!(!app.sandbox.is_stand_in());
    assert_eq!(app.sandbox.root(), Some(a.path()));
    assert_eq!(highlighted(&app), a.path().join("src/main.rs"));

    app.process_command(UiCommand::SetActiveAgent("bb".to_string()));
    assert_eq!(names(&app), ["src", "README.md"], "bb's own, folded");
}

#[test]
fn an_agent_of_another_project_waits_blank_for_its_own_tree() {
    let mut app = app_with_projects();
    let (a, c) = (checkout("a.rs"), checkout("c.rs"));
    show_open_tree(&mut app, a.path());

    app.process_command(UiCommand::SetActiveAgent("cc".to_string()));
    assert!(app.sandbox.rows().is_empty(), "never p1's files");
    assert_eq!(app.sandbox.root(), None);
    assert_eq!(app.side.sandbox_scroll, 0);
    assert_eq!(app.files_empty_text(), None, "blank, not empty");

    app.process_command(UiCommand::SetSandboxRoot(c.path().to_path_buf()));
    assert_eq!(names(&app), ["src", "README.md"]);
    assert_eq!(app.sandbox.root(), Some(c.path()));
}

#[test]
fn an_agent_of_no_project_borrows_no_tree() {
    let mut app = app_with_projects();
    show_open_tree(&mut app, checkout("a.rs").path());
    app.process_command(UiCommand::SetActiveAgent("dd".to_string()));
    assert!(app.sandbox.rows().is_empty());
}

#[test]
fn a_wait_says_it_is_loading_only_after_the_delay_and_asks_one_frame_for_it() {
    let mut app = app_with_projects();
    app.process_command(UiCommand::SetActiveAgent("cc".to_string()));
    assert_eq!(app.files_empty_text(), None);
    assert!(!app.take_files_loading_due(), "not before the delay");

    app.backdate_files_wait(LOADING_DELAY);
    assert!(app.take_files_loading_due(), "a frame to say so");
    assert!(!app.take_files_loading_due(), "once");
    assert_eq!(app.files_empty_text().as_deref(), Some("Loading files…"));

    let empty = tempfile::tempdir().unwrap();
    app.process_command(UiCommand::SetSandboxRoot(empty.path().to_path_buf()));
    assert_eq!(
        app.files_empty_text().as_deref(),
        Some("The workspace is empty."),
        "empty once it is read"
    );
}

#[test]
fn a_new_switch_starts_its_wait_anew() {
    let mut app = app_with_projects();
    app.process_command(UiCommand::SetActiveAgent("cc".to_string()));
    let _ = app.files_empty_text();
    app.backdate_files_wait(LOADING_DELAY);
    app.process_command(UiCommand::SetActiveAgent("dd".to_string()));
    assert_eq!(app.files_empty_text(), None, "blank again for dd");
}

#[test]
fn a_held_wait_stays_blank_however_long_it_waits_until_it_is_read() {
    let mut app = app_with_projects();
    app.hold_loading_waits();
    app.process_command(UiCommand::SetActiveAgent("cc".to_string()));
    assert_eq!(app.files_empty_text(), None);

    app.backdate_files_wait(LOADING_DELAY * 10);
    assert!(!app.take_files_loading_due(), "no frame to say it loads");
    assert_eq!(app.files_empty_text(), None, "still blank");

    let empty = tempfile::tempdir().unwrap();
    app.process_command(UiCommand::SetSandboxRoot(empty.path().to_path_buf()));
    assert_eq!(
        app.files_empty_text().as_deref(),
        Some("The workspace is empty."),
        "read, it says what it found"
    );
}

#[test]
fn the_wait_runs_on_the_frame_clock_not_the_time_frames_take() {
    let mut app = app_with_projects();
    let t0 = std::time::Instant::now();
    app.set_frame_time(Some(t0));
    app.hold_frame_time();
    app.process_command(UiCommand::SetActiveAgent("cc".to_string()));
    assert_eq!(app.files_empty_text(), None, "the first frame waiting");

    app.set_frame_time(Some(t0 + LOADING_DELAY / 2));
    assert_eq!(app.files_empty_text(), None, "half the delay in");
    assert!(!app.take_files_loading_due(), "nothing due yet");

    app.set_frame_time(Some(t0 + LOADING_DELAY));
    assert!(app.take_files_loading_due(), "due by the next frame's time");
    assert_eq!(app.files_empty_text().as_deref(), Some("Loading files…"));
}

#[test]
fn frames_drawn_at_one_time_show_the_same_files_tab() {
    let mut app = app_with_projects();
    app.hold_frame_time();
    app.process_command(UiCommand::SetActiveAgent("cc".to_string()));
    let frame = |app: &mut App| {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 30)).unwrap();
        terminal
            .draw(|frame| crate::render(frame, app, &crate::Theme::cyber()))
            .unwrap();
        terminal.backend().buffer().clone()
    };
    let first = frame(&mut app);
    for _ in 0..3 {
        assert!(frame(&mut app) == first, "the same frame again");
        assert!(!app.take_files_loading_due(), "no frame asked for");
    }
    let held = app.frame_now();
    app.set_frame_time(Some(held + LOADING_DELAY));
    assert!(frame(&mut app) != first, "it says it is loading");
    assert_eq!(app.files_empty_text().as_deref(), Some("Loading files…"));
}
