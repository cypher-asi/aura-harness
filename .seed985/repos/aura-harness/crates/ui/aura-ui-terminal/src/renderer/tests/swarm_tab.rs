//! The SWARM tab drawn: the open channel's tree as list rows, the same in
//! a terminal and, as a pane view, on the desktop.

use super::*;
use crate::app::swarm::tests::channel_app;
use crate::app::ChatTab;
use crate::events::{
    ChannelCommand, MergeEntryView, MergeLiveView, MergeQueueView, MergeStateView, QueuedItemView,
    StageView, UiCommand,
};

/// `r1`'s branch under test, on `build` of `merge` and `build` with no
/// usual times: 75% done whenever it is drawn.
fn testing_queue() -> UiCommand {
    let step = |name: &str, ended: Option<i64>| StageView {
        stage: name.into(),
        started: Some(100),
        ended,
        ..StageView::default()
    };
    UiCommand::Channel(ChannelCommand::SetMergeQueue {
        channel_id: "c1".into(),
        queue: MergeQueueView {
            target: "main".into(),
            entries: vec![MergeEntryView {
                id: "q1".into(),
                branch: "aura/footer".into(),
                agent: Some("R1".into()),
                state: MergeStateView::Running,
                ..MergeEntryView::default()
            }],
            live: vec![MergeLiveView {
                id: "q1".into(),
                running: true,
                started: Some(100),
                stages: vec![step("merge", Some(110)), step("build", None)],
                ..MergeLiveView::default()
            }],
            ..MergeQueueView::default()
        },
    })
}

fn swarm_app() -> crate::App {
    let mut app = channel_app();
    app.process_command(testing_queue());
    app.process_command(UiCommand::ForAgent {
        agent_id: "r1".into(),
        command: Box::new(UiCommand::SetQueue(vec![QueuedItemView {
            id: 1,
            text: "also the links".into(),
            editable: true,
            urgent: false,
        }])),
    });
    app.select_pane_tab(crate::app::PaneTab::Chat(ChatTab::Swarm));
    app
}

/// The chat panel's columns of each of `rows`, its borders left out.
fn chat_rows(rows: &[String]) -> Vec<String> {
    let (_, left, right) = chat_panel(rows);
    rows.iter()
        .map(|row| row.chars().skip(left + 1).take(right - left - 1).collect())
        .collect()
}

fn row<'a>(rows: &'a [String], needle: &str) -> (usize, &'a str) {
    rows.iter()
        .enumerate()
        .find(|(_, row)| row.contains(needle))
        .map_or_else(
            || panic!("no {needle:?} in:\n{}", rows.join("\n")),
            |(at, row)| (at, row.as_str()),
        )
}

/// The row of `needle`, whose second row says `said`.
fn under(rows: &[String], needle: &str, said: &str) -> usize {
    let (at, _) = row(rows, needle);
    let second = rows.get(at + 1).map_or("", String::as_str);
    assert!(second.contains(said), "{needle}: {second}");
    at
}

#[test]
fn test_swarm_draws_the_channel_its_coordinator_leads_members_and_subagents() {
    let mut app = swarm_app();
    let rows = chat_rows(&render_rows_sized(&mut app, 140, 40));
    let channel = under(&rows, "#zode", "1 working · 5 idle · 1 held · 1 testing");
    assert!(row(&rows, "#zode").1.contains("Zode website"));
    let coordinator = under(&rows, "coordinator", "Idle");
    let (lead, line) = row(&rows, "lead ");
    assert!(line.contains("LE"), "its code: {line}");
    let member = under(
        &rows,
        "R1 ",
        "Footer · building 2/5 · testing build 75% · 1 queued",
    );
    assert!(row(&rows, "R1 ").1.contains("├"), "a guide from the lead");
    let (subagent, line) = row(&rows, "subagent");
    assert!(line.contains('└'), "{line}");
    let (finished, _) = row(&rows, "1 finished");
    let held = under(&rows, "R3 ", "Waiting for sign-in");
    let (archived, line) = row(&rows, "ARCHIVED");
    assert!(line.contains('2'), "{line}");
    let order = [
        channel,
        coordinator,
        lead,
        member,
        subagent,
        finished,
        held,
        archived,
    ];
    assert!(order.windows(2).all(|w| w[0] < w[1]), "{order:?}");
    assert!(
        !rows.iter().any(|row| row.contains("Header")),
        "r2 is folded"
    );
    assert!(
        !rows.iter().any(|row| row.contains("MR ")),
        "no merge runner"
    );
}

#[test]
fn test_a_held_member_reads_in_the_warning_color() {
    let mut app = swarm_app();
    let buffer = render_buffer(&mut app, 140);
    let theme = test_theme();
    assert_eq!(
        super::agent_failures::cell_at(&buffer, "Waiting for sign-in").fg,
        theme.colors.warning
    );
}

#[test]
fn test_a_desktop_gets_swarm_as_a_pane_view() {
    let mut app = swarm_app();
    app.set_host_panels(true);
    render_rows_sized(&mut app, 140, 40);
    let tab = crate::app::PaneTab::Chat(ChatTab::Swarm);
    assert!(
        app.pane_views().iter().any(|view| view.tab == tab),
        "SWARM's rows are a list the desktop paints"
    );
    assert_eq!(app.hosted_canvas(), None, "no canvas");
}

#[test]
fn swarm_whitespace_is_not_a_chat_link() {
    use super::copy_buttons::click;
    let (tx, _rx) = tokio::sync::mpsc::channel(64);
    let mut app = swarm_app().with_event_sender(tx);
    let screen = render_rows_sized(&mut app, 140, 40);
    let (_, left, _) = chat_panel(&screen);
    let rows = chat_rows(&screen);
    let (y, line) = row(&rows, "R1 ");
    let code = line.find("R1 ").unwrap();
    let x = line[..code].chars().count();
    assert!(line[..code].ends_with("  "));
    let cell = |x, y| {
        (
            u16::try_from(left + 1 + x).unwrap(),
            u16::try_from(y).unwrap(),
        )
    };
    click(&mut app, cell(x, row(&rows, "ARCHIVED").0 + 2));
    assert_eq!(app.chat_tab(), ChatTab::Swarm, "empty list background");
    click(&mut app, cell(x - 2, y));
    assert_eq!(app.chat_tab(), ChatTab::Swarm, "padding beside the code");
    click(&mut app, cell(x, y));
    assert_eq!(
        app.member_chat().map(|member| member.id.as_str()),
        Some("r1")
    );
}
