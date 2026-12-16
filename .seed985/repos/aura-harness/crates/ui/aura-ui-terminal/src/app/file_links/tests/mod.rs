//! A file path's link: what it goes to, and what a click on it opens.

use super::*;
use crate::app::{DetailView, NotificationType};
use crate::components::{Message, MessageRole};
use crate::events::{UiCommand, UiEvent};
use crate::view::chat::ChatAction;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::Terminal;
use tokio::sync::mpsc;

mod members;
mod repos;
mod resolution;

#[test]
fn a_file_link_round_trips_its_path_and_line() {
    let target = |url: &str| file_link_target(url);
    assert_eq!(
        target(&file_link_url("src/a.rs", Some(42))),
        Some(FileTarget {
            path: "src/a.rs".into(),
            line: Some(42),
            owners: Vec::new(),
        })
    );
    assert_eq!(
        target(&file_link_url(".aura/plans/x.plan.md", None)),
        Some(FileTarget {
            path: ".aura/plans/x.plan.md".into(),
            line: None,
            owners: Vec::new(),
        })
    );
    assert_eq!(target("aura-file:"), None);
    assert_eq!(target("https://x.dev/a.rs"), None);
    assert_eq!(target("aura-agent:a1"), None);
    assert_eq!(link_copy_text("aura-file:src/a.rs:4"), "src/a.rs");
    assert_eq!(link_copy_text("aura-file:src/a.rs:4?in=RUS765"), "src/a.rs");
    assert_eq!(link_copy_text("https://x.dev"), "https://x.dev");
}

#[test]
fn dots_fold_as_written_and_never_climb_past_the_start() {
    let fold = |path: &str| fold_dots(Path::new(path));
    assert_eq!(fold("/w/a/../b/./c.rs"), Some(PathBuf::from("/w/b/c.rs")));
    assert_eq!(fold("/w/../../x"), None);
}

const PLAN: &str = "---\nname: Saved plan\noverview: Read from the file.\ntodos:\n  \
    - id: a\n    content: First\n    status: pending\n---\n\nBody.\n";

/// A workspace, inside a folder that also holds `outside.rs`, with
/// `src/a.rs` (fifty lines) and a plan; and an app whose agent works
/// there.
fn workspace() -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("ws");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join(".aura/plans")).unwrap();
    let body: String = (1..=50).map(|n| format!("line {n}\n")).collect();
    std::fs::write(root.join("src/a.rs"), body).unwrap();
    std::fs::write(root.join(".aura/plans/x.plan.md"), PLAN).unwrap();
    std::fs::write(dir.path().join("outside.rs"), "secret\n").unwrap();
    let mut app = App::new();
    app.process_command(UiCommand::SetSandboxRoot(root));
    (dir, app)
}

fn target(path: &str, line: Option<usize>) -> FileTarget {
    FileTarget {
        path: path.into(),
        line,
        owners: Vec::new(),
    }
}

/// The file view's title and 0-based cursor line, if one is open.
fn file_shown(app: &App) -> Option<(String, usize)> {
    match app.detail_view() {
        Some(DetailView::File(view)) => Some((view.title.clone(), view.vim.line())),
        _ => None,
    }
}

#[test]
fn a_file_opens_in_the_file_view_at_its_line() {
    let (_dir, mut app) = workspace();
    app.open_file_link(&target("src/a.rs", Some(20)));
    assert_eq!(file_shown(&app), Some(("src/a.rs".into(), 19)));
}

#[test]
fn a_plan_opens_as_a_plan_document() {
    let (_dir, mut app) = workspace();
    app.open_file_link(&target(".aura/plans/x.plan.md", None));
    assert!(matches!(
        app.detail_view(),
        Some(DetailView::Plan(doc)) if doc.title == "Saved plan"
    ));
}

#[test]
fn a_path_out_of_the_workspace_or_to_no_file_opens_nothing_and_says_so() {
    let (dir, mut app) = workspace();
    let mut refused = vec!["../outside.rs", "src/gone.rs", "src"];
    #[cfg(unix)]
    {
        let link = dir.path().join("ws/src/link.rs");
        std::os::unix::fs::symlink(dir.path().join("outside.rs"), link).unwrap();
        refused.push("src/link.rs");
    }
    for path in refused {
        app.open_file_link(&target(path, None));
        app.settle_file_lookup();
        assert!(app.detail_view().is_none(), "{path} opened");
        let notice = app.notification().map(|(text, kind)| (text.clone(), *kind));
        assert_eq!(
            notice,
            Some((
                format!("No file {path} in this agent's workspace"),
                NotificationType::Warning
            )),
            "{path}"
        );
    }
}

/// What the app asked machines to read for links, in order: each
/// machine's agent and the path.
fn reads(rx: &mut mpsc::Receiver<UiEvent>) -> Vec<(String, String)> {
    let mut asked = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let UiEvent::ReadAgentFile(request) = event {
            asked.push((request.agent_id, request.path));
        }
    }
    asked
}

/// [`reads`], the paths only.
fn read_paths(rx: &mut mpsc::Receiver<UiEvent>) -> Vec<String> {
    reads(rx).into_iter().map(|(_, path)| path).collect()
}

/// The machine of `agent` answers for `path` with `text`.
fn answer(app: &mut App, agent: &str, path: &str, text: Result<&str, &str>) {
    app.process_command(UiCommand::AgentFile(crate::events::AgentFileText {
        agent_id: agent.into(),
        path: path.into(),
        text: text.map(str::to_string).map_err(str::to_string),
    }));
}

#[test]
fn on_a_machine_the_file_is_asked_for_and_opens_at_its_line_once_read() {
    let (tx, mut rx) = mpsc::channel(16);
    let mut app = App::new();
    app.link.event_tx = Some(tx);
    app.active_agent_id = "aa".into();
    app.process_command(UiCommand::SetSandboxRemote("/workspace".into()));
    reads(&mut rx);

    app.open_file_link(&target("../../etc/passwd", None));
    assert!(reads(&mut rx).is_empty(), "nothing out of the workspace");
    app.open_file_link(&target("./src/../src/a.rs", Some(3)));
    assert_eq!(reads(&mut rx), [("aa".into(), "src/a.rs".into())]);
    let body: String = (1..=10).map(|n| format!("line {n}\n")).collect();
    answer(&mut app, "bb", "src/a.rs", Ok("another machine's"));
    assert!(matches!(app.detail_view(), Some(DetailView::File(view)) if view.is_reading()));
    answer(&mut app, "aa", "src/a.rs", Ok(&body));
    assert_eq!(file_shown(&app), Some(("src/a.rs".into(), 2)));
}

fn draw(app: &mut App) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|frame| crate::renderer::render(frame, app, &crate::Theme::default()))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// The cell `needle` starts on, in the chat's text.
fn cell_of(app: &App, buffer: &Buffer, needle: &str) -> (u16, u16) {
    let area = app.areas.chat_text.expect("the chat is drawn");
    for y in area.top()..area.bottom() {
        let cells: Vec<&str> = (area.left()..area.right())
            .map(|x| buffer[(x, y)].symbol())
            .collect();
        let row = cells.concat();
        if let Some(at) = row.find(needle) {
            let column = row[..at].chars().count();
            return (area.x + u16::try_from(column).unwrap(), y);
        }
    }
    panic!("{needle} is not on screen");
}

/// [`workspace`] with a reply naming two of its files.
fn reply_naming_files() -> (tempfile::TempDir, App) {
    let (dir, mut app) = workspace();
    let reply = "Changed `src/a.rs:20`; the plan is .aura/plans/x.plan.md now.";
    app.add_message(Message::new(MessageRole::Assistant, reply));
    (dir, app)
}

#[test]
fn a_click_on_a_path_in_a_reply_opens_its_file() {
    let (_dir, mut app) = reply_naming_files();
    let buffer = draw(&mut app);
    let (column, row) = cell_of(&app, &buffer, "src/a.rs:20");
    assert!(app.open_link_at(column + 2, row));
    assert_eq!(file_shown(&app), Some(("src/a.rs".into(), 19)));

    // A right click copies the path, not the link.
    app.close_detail();
    let buffer = draw(&mut app);
    let (column, row) = cell_of(&app, &buffer, ".aura/plans/x.plan.md");
    assert!(app.right_click_takes(column, row));
    let copied = app.select.copy_pending_text.as_deref();
    assert_eq!(copied, Some(".aura/plans/x.plan.md"));
}

#[test]
fn the_front_ends_open_link_on_a_path_opens_its_file() {
    let (_dir, mut app) = reply_naming_files();
    app.set_host_chat(true);
    draw(&mut app);
    let view = app.chat_view().expect("handed over");
    let (block, link) = (view.doc.blocks.iter())
        .find_map(|block| {
            let link = block
                .links
                .iter()
                .position(|url| url.as_ref() == "aura-file:.aura/plans/x.plan.md")?;
            Some((block.id, link))
        })
        .expect("the plan's path is a link");
    assert!(app.chat_action(ChatAction::OpenLink { block, link }));
    assert!(matches!(app.detail_view(), Some(DetailView::Plan(_))));
}

#[test]
fn desktop_chat_opens_each_video_once_without_a_detail_even_during_fetch() {
    let (dir, mut app) = workspace();
    let path = dir.path().join("ws/src/clip.mp4");
    std::fs::write(&path, b"\0\0\0\x18ftypisom\0\0\x02\0isomiso2").unwrap();
    let stored = "aura-media:1764590000000-a1b2c3/my%20clip.mp4";
    let (tx, mut rx) = mpsc::channel(16);
    app.link.event_tx = Some(tx);
    app.set_host_chat(true);
    app.add_message(Message::new(
        MessageRole::Assistant,
        &format!("Watch `src/clip.mp4` or [stored]({stored})"),
    ));
    for (index, url) in ["aura-file:src/clip.mp4", stored].into_iter().enumerate() {
        draw(&mut app);
        let view = app.chat_view().unwrap();
        let (block, link) = view
            .doc
            .blocks
            .iter()
            .find_map(|block| {
                let link = block
                    .links
                    .iter()
                    .position(|target| target.as_ref() == url)?;
                Some((block.id, link))
            })
            .expect("rendered video link");
        assert!(app.chat_action(ChatAction::OpenLink { block, link }));
        assert!(app.detail_view().is_none());
        if url == stored {
            assert_eq!(app.opened_links().len(), 1);
            assert!(matches!(rx.try_recv(), Ok(UiEvent::FetchMedia(link)) if link == stored));
            for _ in 0..2 {
                app.process_command(UiCommand::MediaFetched(crate::events::MediaFetched {
                    link: stored.into(),
                    result: Ok(path.clone()),
                }));
            }
        }
        assert!(app.detail_view().is_none());
        assert_eq!(app.opened_links().len(), index + 1);
        assert_eq!(
            app.opened_links()[index],
            path.canonicalize().unwrap().display().to_string()
        );
    }
}
