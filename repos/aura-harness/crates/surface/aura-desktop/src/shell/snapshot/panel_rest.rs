//! INBOX, REPO, TASKS and QUEUE paint from their views exactly as from
//! the grid: a mail row, the repo's list under its strip, a task whose
//! title wraps with its detail under it, and a queue's four-row entries
//! over its target row, docked in a band of its own. A heading's count shows in the window where the
//! terminal draws it.

use super::fixtures::{agent, seed};
use super::panels::{on_row, same_both_ways};
use crate::shell::tests::{stage, Stage};
use aura_ui::events::{
    ChannelCommand, ChannelSummary, MailView, MergeEntryView, MergeQueueView, PlanView, TaskState,
    TaskView, TodoState, TodoView, UiCommand,
};
use aura_ui::repo::{ChangeKind, RepoChange, RepoView};
use aura_ui_terminal::{PaneTab, RecordsTab, SidePanelTab};

const INBOX: PaneTab = PaneTab::Records(RecordsTab::Inbox);
const REPO: PaneTab = PaneTab::Side(SidePanelTab::Repo);
const TASKS: PaneTab = PaneTab::Side(SidePanelTab::Tasks);
const QUEUE: PaneTab = PaneTab::Side(SidePanelTab::ChannelQueue);

pub(super) fn open(h: &mut Stage, tab: PaneTab) {
    h.shell.tabs.front_mut().tui.select_pane_tab(tab);
    h.shell.frame(h.now);
}

fn hover(h: &mut Stage, tab: PaneTab, k: u16) {
    h.shell.pointer_moved(on_row(h, tab, k));
    h.shell.frame(h.now);
}

fn channel() -> ChannelSummary {
    ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "a1".into(),
        members: vec![agent("a1", "Agent01", 0, None)],
        ..ChannelSummary::default()
    }
}

pub(super) fn open_channel(h: &mut Stage) {
    use super::panels::list_of;
    use aura_ui_terminal::AgentsTab;
    use winit::event::MouseButton;
    h.apply([UiCommand::SetChannels(vec![channel()])]);
    let channels = PaneTab::Agents(AgentsTab::Channels);
    open(h, channels);
    let row = list_of(h, channels)
        .rows
        .iter()
        .position(|row| row.item().is_some_and(|item| item.name.contains("zode")))
        .unwrap_or(0);
    h.shell
        .pointer_moved(on_row(h, channels, u16::try_from(row).unwrap_or(0)));
    h.shell.button(MouseButton::Left, true, h.now);
    h.shell.button(MouseButton::Left, false, h.now);
    h.shell.frame(h.now);
}

#[test]
fn inbox_paints_from_its_view() {
    let mut h = stage();
    seed(&mut h);
    h.apply([UiCommand::AddMail(MailView {
        id: 1,
        thread_id: "t1".into(),
        subject: "Review parser changes".into(),
        from_id: "a1".into(),
        from_name: "Lead".into(),
        to_id: "a2".into(),
        to_name: "scout".into(),
        text: "Please check the tokenizer".into(),
        sent_ms: 1_700_000_000_000,
        ..MailView::default()
    })]);
    open(&mut h, INBOX);
    same_both_ways("rest-inbox", &mut h);
    hover(&mut h, INBOX, 0);
    same_both_ways("rest-inbox-hovered", &mut h);
}

#[test]
fn repo_paints_from_its_view() {
    let mut h = stage();
    seed(&mut h);
    h.apply([
        UiCommand::SetActiveAgent("a1".into()),
        UiCommand::SetRepo(Box::new(RepoView {
            agent_id: "a1".into(),
            branch: Some("main".into()),
            head: "bbbb2222".into(),
            upstream: Some("origin/main".into()),
            ahead: 1,
            changes: vec![RepoChange {
                path: "src/lib.rs".into(),
                from: None,
                kind: ChangeKind::Modified,
                staged: true,
                unstaged: false,
            }],
            ..RepoView::default()
        })),
    ]);
    open(&mut h, REPO);
    same_both_ways("rest-repo", &mut h);
}

#[test]
fn tasks_paint_from_their_view() {
    let mut h = stage();
    seed(&mut h);
    h.apply([
        UiCommand::SetPlans(vec![PlanView {
            step: None,
            path: ".aura/plans/auth.plan.md".into(),
            name: "Auth rework".into(),
            todos: vec![TodoView {
                id: None,
                content: "Write the login handler and the session table".into(),
                state: TodoState::InProgress,
                assignee: Some("coder".into()),
                task: None,
                blocked_by: None,
                ready: false,
                proof: None,
            }],
            changed_ms: None,
            stage: None,
        }]),
        UiCommand::SetTasks(vec![TaskView {
            id: "t1".into(),
            title: "Write the login handler and the session table".into(),
            state: TaskState::Cancelled,
            agent_name: "Coder".into(),
            assignee: Some("coder".into()),
            updated_ms: 1_700_000_000_000,
            ..TaskView::default()
        }]),
    ]);
    open(&mut h, TASKS);
    same_both_ways("rest-tasks", &mut h);
}

#[test]
fn queue_paints_from_its_view() {
    let mut h = stage();
    seed(&mut h);
    open_channel(&mut h);
    h.apply([UiCommand::Channel(ChannelCommand::SetMergeQueue {
        channel_id: "c1".into(),
        queue: MergeQueueView {
            target: "main".into(),
            repo: "~/code/zode".into(),
            entries: vec![MergeEntryView {
                id: "q1".into(),
                branch: "fix-parser".into(),
                head: "a1b2c3d".into(),
                agent: Some("RUS201".into()),
                state: aura_ui::events::MergeStateView::Failed,
                queued_at: "2026-12-01T12:00:00Z".into(),
                detail: Some("parser::escapes".into()),
                ..MergeEntryView::default()
            }],
            older: 3,
            ..MergeQueueView::default()
        },
    })]);
    open(&mut h, QUEUE);
    same_both_ways("rest-queue", &mut h);
}

/// Noon of `y-mo-d` on the reader's clock, as RFC 3339: a merge queued
/// then is listed under that day in every time zone, where noon UTC is
/// the next day's early hours east of UTC+12.
fn local_noon(y: i32, mo: u32, d: u32) -> String {
    use chrono::TimeZone;
    chrono::Local
        .with_ymd_and_hms(y, mo, d, 12, 0, 0)
        .earliest()
        .expect("noon is a local time everywhere")
        .to_rfc3339()
}

/// A day heading `day` reads, its chevron Carbon's, open or folded.
fn day(open: bool, day: &str) -> String {
    use aura_ui::icon::Icon;
    let chevron = if open {
        Icon::FoldOpen
    } else {
        Icon::FoldClosed
    };
    format!("{}  {day}", chevron.hosted())
}

#[test]
fn queue_days_fold_on_a_click_in_the_window() {
    use super::panel_docs::{find_text, point_of};
    use winit::event::MouseButton;
    let mut h = stage();
    seed(&mut h);
    open_channel(&mut h);
    let merge = |id: &str, branch: &str, queued_at: &str| MergeEntryView {
        id: id.into(),
        branch: branch.into(),
        state: aura_ui::events::MergeStateView::Merged,
        queued_at: queued_at.into(),
        ..MergeEntryView::default()
    };
    h.apply([UiCommand::Channel(ChannelCommand::SetMergeQueue {
        channel_id: "c1".into(),
        queue: MergeQueueView {
            target: "main".into(),
            entries: vec![
                merge("q2", "fix-lexer", &local_noon(2025, 11, 11)),
                merge("q1", "fix-parser", &local_noon(2025, 11, 10)),
            ],
            ..MergeQueueView::default()
        },
    })]);
    open(&mut h, QUEUE);
    assert!(find_text(&h, &day(true, "TUESDAY")).is_some());
    assert!(find_text(&h, "fix-parser").is_some());
    same_both_ways("rest-queue-days", &mut h);

    h.shell.pointer_moved(point_of(&h, &day(true, "MONDAY")));
    h.shell.button(MouseButton::Left, true, h.now);
    h.shell.button(MouseButton::Left, false, h.now);
    // A one-row day heading folds with the shared motion: its chevron
    // turns over `FOLD`, then rests folded.
    h.now += aura_ui::design::FOLD;
    h.shell.frame(h.now);
    let folded = find_text(&h, &day(false, "MONDAY"));
    assert!(folded.is_some(), "its chevron turns");
    assert!(
        find_text(&h, "fix-parser").is_none(),
        "its merge folds away"
    );
    assert!(find_text(&h, "fix-lexer").is_some(), "the other day stays");
    same_both_ways("rest-queue-day-folded", &mut h);
}

/// What the window shows from `label` on, to its panel's right border,
/// its end trimmed.
fn shown_from(h: &Stage, label: &str) -> String {
    use super::panel_docs::find_text;
    let (x, y) = find_text(h, label).unwrap_or_else(|| panic!("no {label:?} on screen"));
    let y = u16::try_from(y).unwrap_or(u16::MAX);
    let row = h.shell.shown_row(y);
    let text: String = row.iter().skip(x).map(|cell| cell.symbol()).collect();
    text.split('│').next().unwrap_or("").trim_end().to_string()
}

#[test]
fn heading_counts_show_in_the_window_as_in_the_terminal() {
    use aura_ui_terminal::AgentsTab;
    let mut h = stage();
    seed(&mut h);
    let channel = |slug: &str| ChannelSummary {
        id: slug.into(),
        slug: slug.into(),
        coordinator_id: format!("co-{slug}"),
        ..ChannelSummary::default()
    };
    let channels = ["zode", "acme", "globex"].map(channel).to_vec();
    h.apply([UiCommand::SetChannels(channels)]);
    open(&mut h, PaneTab::Agents(AgentsTab::Channels));
    let tui = &mut h.shell.tabs.front_mut().tui;
    let id = tui.add_channel_group().expect("room for a group");
    assert!(tui.rename_channel_group(&id, "companies"));
    for slug in ["acme", "globex"] {
        assert!(tui.move_channel_to_group(slug, Some(&id)));
    }
    h.shell.frame(h.now);
    // The group's heading, painted from its list's view.
    let group = shown_from(&h, "COMPANIES");
    assert!(group.ends_with(" 2"), "{group:?}");
    same_both_ways("rest-heading-counts", &mut h);
}

/// QUEUE open on a queue into `main` with one merge, landed on a
/// Tuesday.
fn one_merge_queue() -> Stage {
    let mut h = stage();
    seed(&mut h);
    open_channel(&mut h);
    h.apply([UiCommand::Channel(ChannelCommand::SetMergeQueue {
        channel_id: "c1".into(),
        queue: MergeQueueView {
            target: "main".into(),
            entries: vec![MergeEntryView {
                id: "q1".into(),
                branch: "fix-parser".into(),
                state: aura_ui::events::MergeStateView::Merged,
                queued_at: local_noon(2025, 11, 11),
                ..MergeEntryView::default()
            }],
            ..MergeQueueView::default()
        },
    })]);
    open(&mut h, QUEUE);
    h
}

#[test]
fn queue_target_row_is_docked_in_a_band_of_its_own_under_the_days() {
    use super::panel_docs::{find_text, point_of};
    use aura_ui::events::UiEvent;
    use aura_ui::icon::Icon;
    use winit::event::MouseButton;
    let mut h = one_merge_queue();
    let (x, y) = find_text(&h, "Merges into main").expect("the target's row");
    let (_, day_y) = find_text(&h, &day(true, "TUESDAY")).expect("the first day");
    assert!(day_y < y, "the days over the docked target");
    let (col, row) = (u16::try_from(x).unwrap(), u16::try_from(y).unwrap());
    let day_row = u16::try_from(day_y).unwrap();
    let tui = &h.shell.tabs.front().tui;
    let band_at = |start: u16| {
        (tui.list_bands().iter())
            .find(|band| band.rows.start == start && band.columns.contains(&col))
            .cloned()
    };
    let target = band_at(row).expect("the target's row is a band");
    assert_eq!(target.rows, row..row + 1, "one row");
    let pitch = h.shell.metrics.list_pitch();
    let days = band_at(day_row).expect("the first day starts the list's band");
    assert_eq!(
        (days.heads.first(), days.lead),
        (Some(&0), Some(pitch.tall(1)))
    );
    let grid = (h.shell.cells.as_slice(), usize::from(h.shell.cols));
    let (top, bottom) = crate::paint::band_row_span(&days, h.shell.metrics, grid, 0);
    assert!(
        (bottom - top - f32::from(pitch.tall(1))).abs() < 0.01,
        "the first day a list row tall: {top}..{bottom}"
    );
    same_both_ways("rest-queue-target", &mut h);

    // Its hold button, an icon at its right end, holds the queue.
    while h.events.try_recv().is_ok() {}
    h.shell.pointer_moved(point_of(&h, Icon::Pause.hosted()));
    h.shell.button(MouseButton::Left, true, h.now);
    h.shell.button(MouseButton::Left, false, h.now);
    let sent: Vec<UiEvent> = std::iter::from_fn(|| h.events.try_recv().ok()).collect();
    assert!(
        sent.iter().any(|event| matches!(
            event,
            UiEvent::QueueAction { action, id: None, .. } if action == "hold"
        )),
        "{sent:?}"
    );
}
