//! A merge of QUEUE in full over the chat: a click on its row opens it
//! as a member's row opens that member's chat, with its run's output as
//! the session sends it; its links work there as on QUEUE.

use super::channel_queue::{open_entry, queue_app_with_events, send_queue, sent, zode_queue, TALL};
use super::*;
use crate::app::HoverTarget;
use crate::events::{ChannelCommand, RunOutput, UiCommand, UiEvent};
use crossterm::event::{MouseButton, MouseEventKind};

/// `#zode`'s queue, its merges started, on QUEUE, with the events the
/// app sends.
fn panel_app() -> (crate::App, tokio::sync::mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = queue_app_with_events();
    let mut queue = zode_queue();
    for entry in &mut queue.entries {
        entry.started_at = Some("2024-11-27T20:40:00Z".to_string());
    }
    send_queue(&mut app, queue);
    (app, rx)
}

#[test]
fn test_a_merge_opens_over_the_chat_with_its_runs_output() {
    let (mut app, mut rx) = panel_app();
    open_entry(&mut app, "escapes");
    let watched = sent(&mut rx).into_iter().find_map(|event| match event {
        UiEvent::WatchMergeRunner {
            channel_id,
            on: true,
            entry,
        } => Some((channel_id, entry)),
        _ => None,
    });
    assert_eq!(watched, Some(("c1".to_string(), Some("q2".to_string()))));
    let rows = render_rows_sized(&mut app, 140, TALL);
    line_with(&rows, "OUTPUT  No output kept.");

    app.process_command(UiCommand::Channel(ChannelCommand::MergeRunnerOutput {
        channel_id: "c1".to_string(),
        entry_id: "q2".to_string(),
        output: RunOutput {
            attempt: 2,
            text: "test escapes ... FAILED\n".to_string(),
            skipped: 0,
            restart: false,
            path: Some("/work/logs/q2-2.log".to_string()),
        },
    }));
    let rows = render_rows_sized(&mut app, 140, TALL);
    let output = line_with(&rows, "OUTPUT  full log /work/logs/q2-2.log");
    assert!(rows[output + 1].contains("test escapes ... FAILED"));

    app.close_detail();
    let closed = sent(&mut rx)
        .into_iter()
        .any(|event| matches!(event, UiEvent::WatchMergeRunner { on: false, .. }));
    assert!(closed, "closing stops the output");
}

#[test]
fn test_the_panels_action_does_what_it_says_on_queue() {
    let (mut app, mut rx) = panel_app();
    open_entry(&mut app, "escapes");
    let rows = render_rows_sized(&mut app, 140, TALL);
    let y = line_with(&rows, "Queue again");
    let x = u16::try_from(char_column(&rows[y], "Queue again")).unwrap_or(0);
    let at = (x + 1, u16::try_from(y).unwrap_or(0));
    mouse_at(&mut app, MouseEventKind::Moved, at);
    assert!(matches!(app.hover(), Some(HoverTarget::MergeEntryLink(_))));
    let _ = sent(&mut rx);
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
    let requeued = sent(&mut rx).into_iter().any(|event| {
        matches!(
            event,
            UiEvent::QueueAction { action, id, .. } if action == "requeue" && id.as_deref() == Some("q2")
        )
    });
    assert!(requeued);
}

#[test]
fn test_a_merge_gone_from_the_queue_says_so() {
    let (mut app, _rx) = panel_app();
    open_entry(&mut app, "escapes");
    let mut queue = zode_queue();
    queue.entries.retain(|entry| entry.id != "q2");
    send_queue(&mut app, queue);
    let rows = render_rows_sized(&mut app, 140, TALL);
    line_with(&rows, "MERGE Q2");
    line_with(&rows, "q2 is no longer in the queue.");
}

/// The runner's worktree, as cargo names it in a run's output.
const WORKTREE: &str = "/home/boxd/aura-queue/8ca31cee/work/repo-1e3d4a3f4457700b/worktree";

/// The screen of `app`, wide enough for a tidied `Compiling` line.
fn wide_buffer(app: &mut crate::App) -> ratatui::buffer::Buffer {
    let backend = ratatui::backend::TestBackend::new(260, TALL);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    let theme = test_theme();
    terminal
        .draw(|frame| super::super::render(frame, app, &theme))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// A build step's output, as the runner printed it, sent for `q2`.
fn send_build_output(app: &mut crate::App) -> String {
    let text = format!(
        "\u{25b8} build \u{b7} build: bash .aura/queue-check.sh build \u{b7} 21:29:36\n\
         queue-check: harness: cargo build --lib --bins -p aura -p aura-agent\n\
         \x20  Compiling aura-exec-merge-queue v0.1.0 \
         ({WORKTREE}/repos/aura-harness/crates/exec/aura-exec-merge-queue)\n\
         error[E0425]: cannot find value `x` in this scope\n"
    );
    app.process_command(UiCommand::Channel(ChannelCommand::MergeRunnerOutput {
        channel_id: "c1".to_string(),
        entry_id: "q2".to_string(),
        output: RunOutput {
            attempt: 2,
            text: text.clone(),
            path: Some("/work/logs/q2-2.log".to_string()),
            ..RunOutput::default()
        },
    }));
    text
}

#[test]
fn test_a_runs_output_reads_in_tiers_with_runner_paths_shortened() {
    let (mut app, _rx) = panel_app();
    open_entry(&mut app, "escapes");
    send_build_output(&mut app);
    let buffer = wide_buffer(&mut app);
    let colors = test_theme().colors;
    let fg = |y: u16, needle: &str| find_cell(&buffer, y, needle).map(|(_, style)| style.fg);
    let header = row_of(
        &buffer,
        "\u{25b8} build \u{b7} bash .aura/queue-check.sh build",
    );
    assert_eq!(fg(header, "\u{25b8} build"), Some(Some(colors.text)));
    assert_eq!(fg(header, "21:29:36"), Some(Some(colors.secondary)));
    let command = row_of(&buffer, "queue-check: harness: cargo build --lib");
    assert_eq!(fg(command, "harness"), Some(Some(colors.text)));
    assert_eq!(fg(command, "--lib"), Some(Some(colors.secondary)));
    let compiling = row_of(
        &buffer,
        "Compiling aura-exec-merge-queue v0.1.0 (repos/aura-harness/crates/exec/aura-exec-merge-queue)",
    );
    assert_eq!(fg(compiling, "Compiling"), Some(Some(colors.secondary)));
    assert_eq!(
        fg(compiling, "aura-exec-merge-queue v"),
        Some(Some(colors.text))
    );
    assert_eq!(fg(compiling, "v0.1.0"), Some(Some(colors.secondary)));
    let error = row_of(&buffer, "error[E0425]");
    assert_eq!(error, compiling + 1, "the Compiling line fits on one row");
    assert_eq!(fg(error, "error[E0425]"), Some(Some(colors.error)));
    assert_eq!(fg(error, "this scope"), Some(Some(colors.error)));
}

#[test]
fn test_the_output_headings_copy_button_copies_the_run_as_it_came() {
    let (mut app, _rx) = panel_app();
    open_entry(&mut app, "escapes");
    let raw = send_build_output(&mut app);
    let buffer = wide_buffer(&mut app);
    let heading = row_of(&buffer, "OUTPUT  full log /work/logs/q2-2.log");
    let (x, _) = find_cell(&buffer, heading, "Copy").expect("a copy button on the heading");
    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (x, heading),
    );
    mouse_at(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        (x, heading),
    );
    let buffer = wide_buffer(&mut app);
    let copied = app.take_copy_text(&buffer).expect("the run's output");
    assert_eq!(copied, raw.trim_end());
    assert!(copied.contains(WORKTREE), "its paths in full");
    assert!(copied.contains("build: bash"), "its header as it came");
    row_of(&buffer, "Copied");
}

#[test]
fn test_the_output_copy_button_copies_where_the_front_end_paints_panels() {
    let (mut app, _rx) = panel_app();
    open_entry(&mut app, "escapes");
    // Once open: QUEUE's row is found on the grid, which hosting blanks.
    app.set_host_panels(true);
    app.set_host_chat(true);
    let raw = send_build_output(&mut app);
    let buffer = wide_buffer(&mut app);
    let heading = row_of(&buffer, "OUTPUT  full log /work/logs/q2-2.log");
    let (x, _) = find_cell(&buffer, heading, "Copy").expect("a copy button on the heading");
    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (x, heading),
    );
    mouse_at(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        (x, heading),
    );
    let buffer = wide_buffer(&mut app);
    let copied = app.take_copy_text(&buffer).expect("the run's output");
    assert_eq!(copied, raw.trim_end());
    row_of(&buffer, "Copied");
}

/// The copy button on the `OUTPUT` heading of `buffer`: its row, the
/// column of its icon and of its label's first letter.
fn output_copy_button(buffer: &ratatui::buffer::Buffer, hosted: bool) -> (u16, u16, u16) {
    let heading = row_of(buffer, "OUTPUT  full log /work/logs/q2-2.log");
    let (label, _) = find_cell(buffer, heading, "Copy").expect("a copy button on the heading");
    let glyph = crate::Icon::Copy.glyph(hosted);
    let (icon, _) = find_cell(buffer, heading, glyph).expect("the copy icon");
    (heading, icon, label)
}

#[test]
fn test_the_output_copy_buttons_label_keeps_the_icon_gap_and_the_gap_takes_the_pointer() {
    use crate::design::{ICON_COLUMNS, ICON_GAP};
    for hosted in [false, true] {
        let (mut app, _rx) = panel_app();
        open_entry(&mut app, "escapes");
        app.set_host_panels(hosted);
        app.set_host_chat(hosted);
        app.set_host_icons(hosted);
        let raw = send_build_output(&mut app);
        let buffer = wide_buffer(&mut app);
        let (y, icon, label) = output_copy_button(&buffer, hosted);
        let gap = u16::try_from(ICON_COLUMNS + ICON_GAP).unwrap();
        assert_eq!(label - icon, gap, "hosted {hosted}");
        assert!((icon + 1..label).all(|x| buffer[(x, y)].symbol() == " "));

        // The pointer on the gap lights the icon, the gap and the label.
        mouse_at(&mut app, MouseEventKind::Moved, (label - 1, y));
        let key = crate::app::CopyKey::RunOutput;
        assert_eq!(app.hover(), Some(HoverTarget::CopyButton(key)));
        let buffer = wide_buffer(&mut app);
        let lit = test_theme().colors.surface_hover;
        for x in icon..label + 4 {
            assert_eq!(buffer[(x, y)].bg, lit, "hosted {hosted} column {x}");
        }

        // A click on the gap copies, as one on the icon or label does.
        mouse_at(
            &mut app,
            MouseEventKind::Down(MouseButton::Left),
            (label - 1, y),
        );
        mouse_at(
            &mut app,
            MouseEventKind::Up(MouseButton::Left),
            (label - 1, y),
        );
        let buffer = wide_buffer(&mut app);
        let copied = app.take_copy_text(&buffer).expect("the run's output");
        assert_eq!(copied, raw.trim_end(), "hosted {hosted}");
    }
}
