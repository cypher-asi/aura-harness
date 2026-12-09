//! A file link in a member's checkout: looked for in the checkout of the
//! member it names or that wrote it, on this computer or on its cloud
//! machine, then in the agent on screen's and the project's folder.

use super::*;
use crate::events::{AgentSummary, ChannelSummary, ProjectSummary};
use crate::host::{PlacementState, PlacementView};
use crate::workspace::WorkspaceView;

/// The coordinator `co`, on screen, whose workspace is the project
/// folder; `RUS765` (`m1`), a local member with a worktree of its own;
/// `RUS766` (`m2`), a cloud member; and the app's requests to the
/// session. The project folder holds `src/a.rs` and `src/main_only.rs`;
/// the worktree its own `src/a.rs` and a plan.
struct Channel {
    _dir: tempfile::TempDir,
    app: App,
    rx: mpsc::Receiver<UiEvent>,
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn member(id: &str, code: &str, folder: &Path) -> AgentSummary {
    AgentSummary {
        id: id.into(),
        name: code.into(),
        code: Some(code.into()),
        project_id: Some("p1".into()),
        workspace: Some(WorkspaceView {
            folder: Some(folder.display().to_string()),
            ..WorkspaceView::default()
        }),
        ..AgentSummary::default()
    }
}

fn channel() -> Channel {
    let dir = tempfile::tempdir().unwrap();
    let (project, worktree) = (dir.path().join("project"), dir.path().join("rus765"));
    write(&project.join("src/a.rs"), "main\n");
    write(&project.join("src/main_only.rs"), "main only\n");
    let body: String = (1..=5).map(|n| format!("worktree {n}\n")).collect();
    write(&worktree.join("src/a.rs"), &body);
    write(&worktree.join(".aura/plans/x.plan.md"), PLAN);
    let (tx, rx) = mpsc::channel(16);
    let mut app = App::new();
    app.link.event_tx = Some(tx);
    app.active_agent_id = "co".into();
    app.agents = vec![AgentSummary {
        id: "co".into(),
        code: Some("COO2".into()),
        project_id: Some("p1".into()),
        ..AgentSummary::default()
    }];
    app.project_list.projects = vec![ProjectSummary {
        id: "p1".into(),
        folder: project.display().to_string(),
        ..ProjectSummary::default()
    }];
    app.process_command(UiCommand::SetChannels(vec![ChannelSummary {
        id: "c1".into(),
        coordinator_id: "co".into(),
        members: vec![member("m1", "RUS765", &worktree), member("m2", "RUS766", &project)],
        ..ChannelSummary::default()
    }]));
    app.process_command(UiCommand::SetPlacement {
        agent_id: "m2".into(),
        state: PlacementState {
            placement: PlacementView::Cloud,
            ..PlacementState::default()
        },
    });
    app.process_command(UiCommand::SetSandboxRoot(project));
    Channel { _dir: dir, app, rx }
}

fn owned(path: &str, line: Option<usize>, owners: &[&str]) -> FileTarget {
    FileTarget {
        owners: owners.iter().map(ToString::to_string).collect(),
        ..target(path, line)
    }
}

fn notice(app: &App) -> Option<String> {
    app.notification().map(|(text, _)| text.clone())
}

fn plan_shown(app: &App) -> bool {
    matches!(app.detail_view(), Some(DetailView::Plan(doc)) if doc.title == "Saved plan")
}

#[test]
fn a_local_member_s_file_opens_from_its_worktree_by_id_or_code() {
    let Channel { mut app, .. } = channel();
    app.open_file_link(&owned(".aura/plans/x.plan.md", None, &["m1"]));
    assert!(plan_shown(&app), "{:?}", notice(&app));

    app.close_detail();
    app.open_file_link(&owned("src/a.rs", Some(3), &["RUS765"]));
    let shown = file_shown(&app);
    assert_eq!(shown, Some(("src/a.rs \u{b7} RUS765's checkout".into(), 2)));
}

#[test]
fn a_file_the_member_lacks_opens_from_the_agent_on_screen() {
    let Channel { mut app, .. } = channel();
    app.open_file_link(&owned("src/main_only.rs", None, &["m1"]));
    assert_eq!(file_shown(&app), Some(("src/main_only.rs".into(), 0)));
}

#[test]
fn a_file_found_nowhere_says_every_place_looked_in() {
    let Channel { mut app, .. } = channel();
    app.open_file_link(&owned("src/gone.rs", None, &["RUS765"]));
    app.settle_file_lookup();
    assert!(app.detail_view().is_none());
    assert_eq!(
        notice(&app).as_deref(),
        Some("No file src/gone.rs in RUS765's checkout or this agent's workspace")
    );
}

#[test]
fn a_cloud_member_s_file_is_read_from_its_machine() {
    let Channel { mut app, mut rx, .. } = channel();
    read_paths(&mut rx);
    app.open_file_link(&owned(".aura/plans/y.plan.md", None, &["RUS766"]));
    assert_eq!(
        reads(&mut rx),
        [("m2".into(), ".aura/plans/y.plan.md".into())]
    );
    answer(&mut app, "m2", ".aura/plans/y.plan.md", Ok(PLAN));
    assert!(plan_shown(&app));
}

#[test]
fn a_cloud_member_without_the_file_falls_back_to_the_agent_on_screen() {
    let Channel { mut app, mut rx, .. } = channel();
    read_paths(&mut rx);
    app.open_file_link(&owned("src/main_only.rs", None, &["m2"]));
    assert_eq!(read_paths(&mut rx), ["src/main_only.rs"]);
    answer(&mut app, "m2", "src/main_only.rs", Err("not found"));
    assert_eq!(file_shown(&app), Some(("src/main_only.rs".into(), 0)));

    app.close_detail();
    app.open_file_link(&owned("nope/zzz.rs", None, &["m2"]));
    answer(&mut app, "m2", "nope/zzz.rs", Err("not found"));
    app.settle_file_lookup();
    assert_eq!(
        notice(&app).as_deref(),
        Some("No file nope/zzz.rs in RUS766's cloud machine (not found) or this agent's workspace")
    );
}

#[test]
fn a_sleeping_member_s_machine_is_not_asked() {
    let Channel { mut app, mut rx, .. } = channel();
    app.process_command(UiCommand::SetPlacement {
        agent_id: "m2".into(),
        state: PlacementState {
            placement: PlacementView::Cloud,
            asleep: true,
            ..PlacementState::default()
        },
    });
    read_paths(&mut rx);
    app.open_file_link(&owned("nope/zzz.rs", None, &["m2"]));
    app.settle_file_lookup();
    assert!(read_paths(&mut rx).is_empty());
    assert_eq!(
        notice(&app).as_deref(),
        Some("No file nope/zzz.rs in RUS766's cloud machine (asleep) or this agent's workspace")
    );
}

#[test]
fn an_unknown_owner_leaves_the_agent_on_screen_and_the_project() {
    let Channel { mut app, .. } = channel();
    app.open_file_link(&owned("src/a.rs", None, &["ZZZ9", "nobody"]));
    assert_eq!(file_shown(&app), Some(("src/a.rs".into(), 0)));
}

/// Click the link drawn at `needle` in the chat.
fn click(app: &mut App, needle: &str) {
    let buffer = draw(app);
    let (column, row) = cell_of(app, &buffer, needle);
    assert!(app.open_link_at(column + 1, row), "{needle} is a link");
}

#[test]
fn a_path_the_coordinator_puts_in_a_member_s_checkout_opens_there() {
    let Channel { mut app, .. } = channel();
    let reply = "A draft plan is at `.aura/plans/x.plan.md` in RUS765's own checkout.";
    app.add_message(Message::new(MessageRole::Assistant, reply));
    click(&mut app, ".aura/plans/x.plan.md");
    assert!(plan_shown(&app), "{:?}", notice(&app));
}

#[test]
fn a_member_s_code_before_a_path_names_its_checkout() {
    let Channel { mut app, .. } = channel();
    let reply = "Both differ: see `RUS765:src/a.rs:4` and src/a.rs here.";
    app.add_message(Message::new(MessageRole::Assistant, reply));
    click(&mut app, "RUS765:src/a.rs:4");
    let shown = file_shown(&app);
    assert_eq!(shown, Some(("src/a.rs \u{b7} RUS765's checkout".into(), 3)));

    app.close_detail();
    click(&mut app, "src/a.rs here");
    assert_eq!(file_shown(&app), Some(("src/a.rs".into(), 0)));
}

#[test]
fn zz_debug() {
    let Channel { mut app, mut rx, .. } = channel();
    eprintln!("root {:?} remote {}", app.sandbox.root(), app.sandbox.is_remote());
    eprintln!("checkouts {:?}", app.link_checkouts(&[]));
    app.open_file_link(&owned("src/a.rs", None, &[]));
    eprintln!("reads {:?} menu {:?} view {:?}", reads(&mut rx), app.context_menu().is_some(), app.detail_view().is_some());
    panic!();
}
