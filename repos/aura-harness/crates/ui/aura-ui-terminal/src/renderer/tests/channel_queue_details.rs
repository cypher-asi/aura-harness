//! QUEUE's entry details: a click on an entry's branch opens them in the
//! app's standard dialog, the model picker's box, centred with a close
//! button, closed by Esc, the button or a press off it; the arrow at the end of the branch's row opens the entry's
//! PR, else its branch on GitHub, and is left out with neither. In the
//! modal the agent's code opens the agent, its arrow opens the same page,
//! a running entry's Live run opens its live run over the chat, and a
//! drag selects its text.

use super::channel_queue::{press, queue_app_with_events, send_queue, sent, zode_queue, TALL};
use super::*;
use crate::app::Dialog;
use crate::events::{AgentSummary, MergeQueueView, UiCommand, UiEvent};
use crossterm::event::{KeyCode, MouseButton, MouseEventKind};

/// The external-link arrow as a terminal draws it.
const ARROW: &str = crate::Icon::Launch.fallback();

/// `#zode`'s queue in a repo on GitHub: the running `feat/lexer` (q3),
/// the failed `fix/escapes` (q2) with its tests and output, and the
/// merged `docs/readme` (q1) with a PR; `RE36`, who pushed them, listed.
fn app() -> (crate::App, tokio::sync::mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = queue_app_with_events();
    app.process_command(UiCommand::SetAgents(vec![AgentSummary {
        id: "re".to_string(),
        name: "rust-engineer #36".to_string(),
        code: Some("RE36".to_string()),
        running: true,
        ..AgentSummary::default()
    }]));
    send_queue(&mut app, queue(Some("https://github.com/o/r")));
    (app, rx)
}

fn queue(web: Option<&str>) -> MergeQueueView {
    let mut queue = zode_queue();
    queue.web = web.map(str::to_string);
    queue.entries[1].failing_tests = vec!["parser::escapes".to_string()];
    queue.entries[1].failure_excerpt = Some("assertion `left == right` failed".to_string());
    queue.entries[1].tested_on = Some("aura-queue-1a2b".to_string());
    queue.entries[1].commit_node = Some("C2".into());
    queue.entries[2].pr_node = Some("PR12".into());
    queue.entries[2].pr = Some("https://github.com/o/r/pull/12".to_string());
    queue
}

fn screen(app: &mut crate::App) -> Vec<String> {
    render_rows_sized(app, 140, TALL)
}

/// Where `text` starts on the first row showing it.
fn at(rows: &[String], text: &str) -> (u16, u16) {
    let row = line_with(rows, text);
    let x = char_column(&rows[row], text);
    (
        u16::try_from(x).unwrap_or_default(),
        u16::try_from(row).unwrap_or_default(),
    )
}

/// Where the arrow is on the row of `branch`, if it has one.
fn arrow_by(rows: &[String], branch: &str) -> Option<(u16, u16)> {
    let row = line_with(rows, branch);
    rows[row].contains(ARROW).then(|| {
        let x = char_column(&rows[row], ARROW);
        (
            u16::try_from(x).unwrap_or_default(),
            u16::try_from(row).unwrap_or_default(),
        )
    })
}

fn click(app: &mut crate::App, point: (u16, u16)) {
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), point);
    mouse_at(app, MouseEventKind::Up(MouseButton::Left), point);
}

/// Open `branch`'s details by a click on it, and draw them.
fn open_details(app: &mut crate::App, branch: &str) -> Vec<String> {
    let rows = screen(app);
    click(app, at(&rows, branch));
    assert_eq!(app.dialog(), Some(Dialog::MergeEntry), "{branch}");
    screen(app)
}

#[test]
fn test_the_arrow_requests_the_pr_else_the_commit() {
    let (mut app, _rx) = app();
    let rows = screen(&mut app);
    let pr = arrow_by(&rows, "docs/readme").expect("an arrow by the PR's entry");
    click(&mut app, pr);
    assert_eq!(app.opened_links(), ["aura-github:pr:PR12"]);
    assert_eq!(app.dialog(), None, "the arrow opens no details");

    let branch = arrow_by(&rows, "fix/escapes").expect("an arrow with no PR");
    click(&mut app, branch);
    assert_eq!(
        app.opened_links().last().map(String::as_str),
        Some("aura-github:commit:C2")
    );
}

/// The #zpay case: a row landed before its repo was renamed keeps its
/// cached PR address and the queue still has a repo page, but no verified
/// identity. Its history reads as it was; nothing it shows opens a page.
#[test]
fn test_legacy_history_with_a_cached_pr_and_repo_page_opens_nothing() {
    let (mut app, _rx) = app();
    let mut stale = queue(Some("https://github.com/o/renamed"));
    stale.entries[1].commit_node = None;
    stale.entries[2].pr_node = None;
    send_queue(&mut app, stale);
    let rows = screen(&mut app);
    assert_eq!(arrow_by(&rows, "docs/readme"), None, "no arrow");
    assert_eq!(arrow_by(&rows, "fix/escapes"), None, "no branch guess");
    let details = open_details(&mut app, "docs/readme").join("\n");
    assert!(details.contains("#12, no verified link"), "{details}");
    assert!(!details.contains("Open PR"), "{details}");
    press(&mut app, KeyCode::Esc);
    click(&mut app, at(&rows, "PR #12"));
    assert!(app.opened_links().is_empty(), "the old number is history");

    super::channel_queue::open_entry(&mut app, "escapes");
    let rows = screen(&mut app);
    click(&mut app, at(&rows, "fix/escapes"));
    assert!(app.opened_links().is_empty(), "a branch name never opens");
    assert!(rows.join("\n").contains("no verified link"));
}

#[test]
fn test_the_detail_panel_names_the_branch_and_links_the_recorded_commit() {
    let (mut app, _rx) = app();
    super::channel_queue::open_entry(&mut app, "escapes");
    let rows = screen(&mut app);
    click(&mut app, at(&rows, "fix/escapes"));
    assert!(app.opened_links().is_empty(), "the branch is a label");
    click(&mut app, at(&rows, "on GitHub"));
    assert_eq!(app.opened_links(), ["aura-github:commit:C2"]);
}

#[test]
fn test_the_pointer_on_the_arrow_lights_it_and_not_the_entry_s_branch() {
    use ratatui::style::Modifier;
    let (mut app, _rx) = app();
    let rows = screen(&mut app);
    let arrow = arrow_by(&rows, "fix/escapes").unwrap();
    mouse_at(&mut app, MouseEventKind::Moved, arrow);
    assert!(app.hovers_link(), "a hand over the arrow");
    let theme = test_theme();
    let lit = super::channel_queue::queue_buffer(&mut app, &theme);
    assert_eq!(lit[arrow].bg, theme.colors.surface_hover, "lit");
    let branch = at(&rows, "fix/escapes");
    assert!(!lit[branch].modifier.contains(Modifier::UNDERLINED));
}

#[test]
fn test_the_details_show_every_fact_and_esc_closes_them() {
    let (mut app, _rx) = app();
    let shown = open_details(&mut app, "fix/escapes").join("\n");
    for fact in [
        "MERGE Q2",
        "fix/escapes",
        "RE36",
        "q2",
        "Queued",
        "Finished",
        "aura-queue-1a2b",
        "cargo test failed",
        "parser::escapes",
        "assertion `left == right` failed",
        "Open commit",
    ] {
        assert!(shown.contains(fact), "{fact}:\n{shown}");
    }
    assert!(!shown.contains("Live run"), "only a running entry has it");
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.dialog(), None);
    assert_eq!(app.entry_modal_id(), None);
}

#[test]
fn test_the_close_button_closes_the_details() {
    let (mut app, _rx) = app();
    open_details(&mut app, "docs/readme");
    let close = app.modal_area().and_then(|area| area.close).expect("an X");
    click(&mut app, (close.x, close.y));
    assert_eq!(app.dialog(), None);
}

/// Where the model picker's box is drawn on `app`'s screen, opened by
/// `/model` with one model listed.
fn model_picker_frame(app: &mut crate::App) -> ratatui::layout::Rect {
    use crate::events::ModelOptionView;
    app.process_command(UiCommand::SetModels {
        options: vec![ModelOptionView {
            id: "gate".to_string(),
            label: "Gate".to_string(),
            local: false,
            installed: true,
            group: "Gate".to_string(),
            provider: None,
            available: true,
            context_window: None,
        }],
        current: "gate".to_string(),
        route: None,
        user: None,
        account: None,
        linked: Vec::new(),
        plans: Vec::new(),
        thinking: None,
    });
    submit(app, "/model");
    assert_eq!(app.dialog(), Some(Dialog::ModelSelector));
    screen(app);
    let frame = app.modal_area().expect("the picker is drawn").frame;
    press(app, KeyCode::Esc);
    frame
}

#[test]
fn test_the_details_open_in_the_model_picker_s_box_not_over_the_whole_screen() {
    let (mut app, _rx) = app();
    let picker = model_picker_frame(&mut app);
    open_details(&mut app, "docs/readme");
    let frame = app.modal_area().expect("the details are drawn").frame;
    assert_eq!(frame.width, crate::components::STANDARD_WIDTH, "{frame:?}");
    assert_eq!(
        (frame.x, frame.width),
        (picker.x, picker.width),
        "the picker's columns: {frame:?} {picker:?}"
    );
    assert!(frame.width < 140 && frame.height < TALL, "{frame:?}");
    let centre = |x: u16, width: u16| 2 * x + width;
    assert!(
        centre(frame.x, frame.width).abs_diff(140) <= 1,
        "centred: {frame:?}"
    );
}

#[test]
fn test_a_press_off_the_details_closes_them_as_it_closes_the_picker() {
    let (mut app, _rx) = app();
    open_details(&mut app, "fix/escapes");
    let frame = app.modal_area().expect("the details are drawn").frame;
    click(&mut app, (frame.x + 2, frame.y + 2));
    assert_eq!(
        app.dialog(),
        Some(Dialog::MergeEntry),
        "a press inside keeps it"
    );
    click(&mut app, (0, frame.bottom()));
    assert_eq!(app.dialog(), None, "a press off it closes it");
    assert_eq!(app.entry_modal_id(), None);
}

#[test]
fn test_the_details_arrow_opens_the_pr_and_the_agent_opens_the_agent() {
    let (mut app, mut rx) = app();
    let shown = open_details(&mut app, "docs/readme");
    assert!(shown.join("\n").contains("#12"), "{shown:?}");
    click(&mut app, at(&shown, "Open PR"));
    assert_eq!(app.opened_links(), ["aura-github:pr:PR12"]);
    assert_eq!(app.dialog(), Some(Dialog::MergeEntry), "still open");

    let shown = screen(&mut app);
    let agent = line_with(&shown, "Agent");
    let x = char_column(&shown[agent], "RE36");
    sent(&mut rx);
    click(
        &mut app,
        (
            u16::try_from(x).unwrap_or_default(),
            u16::try_from(agent).unwrap_or_default(),
        ),
    );
    let events = sent(&mut rx);
    assert!(
        events.iter().any(|event| matches!(
            event,
            UiEvent::SelectAgent(id) | UiEvent::FocusAgent(id) if id == "re"
        )),
        "{events:?}"
    );
    assert_eq!(app.dialog(), None, "the agent comes on screen");
}

#[test]
fn test_a_running_entry_s_live_run_opens_its_live_run_over_the_chat() {
    let (mut app, mut rx) = app();
    let shown = open_details(&mut app, "feat/lexer");
    sent(&mut rx);
    click(&mut app, at(&shown, "Live run"));
    assert_eq!(app.dialog(), None, "the modal closes first");
    let panel = app.merge_entry_panel().map(|panel| panel.entry_id.clone());
    assert_eq!(panel.as_deref(), Some("q3"), "the entry panel on it");
    assert!(app.runner_panel().is_none(), "not the all-runs view");
    let events = sent(&mut rx);
    assert!(
        events.iter().any(|event| matches!(
            event,
            UiEvent::WatchMergeRunner { entry: Some(id), .. } if id == "q3"
        )),
        "its output is watched: {events:?}"
    );
}

#[test]
fn test_a_drag_over_the_details_selects_their_text_to_copy() {
    let (mut app, _rx) = app();
    let shown = open_details(&mut app, "fix/escapes");
    let from = at(&shown, "Entry");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), from);
    mouse_at(
        &mut app,
        MouseEventKind::Drag(MouseButton::Left),
        (from.0 + 12, from.1),
    );
    mouse_at(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        (from.0 + 12, from.1),
    );
    assert!(app.copy_pending(), "the selection is copied");
    assert_eq!(
        app.dialog(),
        Some(Dialog::MergeEntry),
        "and the modal stays"
    );
}
