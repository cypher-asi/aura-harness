//! HISTORY lists the messages the user typed to the coordinator, which
//! stay in its conversation and are no posts, among the user's posts.

use super::channels::channels_app;
use super::*;
use crate::app::{HistoryKind, PaneTab, SidePanelTab};
use crate::components::MessageRole;
use crate::events::ChannelCommand;
use crate::events::{prompt_key, ChannelPostAuthor, ChannelPostView, MessageData, UiCommand};
use crossterm::event::{MouseButton, MouseEventKind};

const LONG: &str = "Please make every link in the footer open in a new tab, and while you \
                    are there check the privacy link points at the new policy page as well";

/// 2024-01-02, long before today.
const DAY: u64 = 1_704_200_000_000;

fn at(role: MessageRole, text: &str, ms: u64) -> MessageData {
    MessageData {
        timestamp_ms: Some(DAY + ms),
        ..MessageData::new(role, text)
    }
}

/// `#zode` open on its coordinator's chat: two messages typed to the
/// coordinator far back, mail from an agent, a long reply after them, and
/// one post to a member, on the HISTORY tab.
fn typed_app() -> crate::App {
    typed_app_with(Vec::new())
}

/// [`typed_app`] with `more` in the coordinator's chat after the typed
/// messages.
fn typed_app_with(more: Vec<MessageData>) -> crate::App {
    let mut app = channels_app();
    // On a held clock: a jump's flash lasts as long as the test says,
    // however long the machine takes between the frame that lit it and
    // the test's look at it.
    app.hold_frame_time();
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    app.open_channel_by_id("c1");
    let mut history = vec![
        at(MessageRole::User, LONG, 1_000),
        at(MessageRole::Assistant, "On it.", 2_000),
        at(
            MessageRole::User,
            "WK1: Footer done\n(inbox reply 3 from WK1, Footer)\nAll links fixed.",
            3_000,
        ),
        at(MessageRole::User, "now ship it", 4_000),
    ];
    history.extend(more);
    history.extend((0..80).map(|n| at(MessageRole::Assistant, &format!("note {n}"), 10_000 + n)));
    app.process_command(UiCommand::LoadConversation(history));
    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".to_string(),
        posts: vec![ChannelPostView {
            seq: 1,
            author: ChannelPostAuthor::User,
            text: "@WK1 check the footer".to_string(),
            at_ms: DAY + 3_500,
            ..ChannelPostView::default()
        }],
    }));
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelHistory));
    app
}

fn listed(app: &crate::App) -> Vec<(HistoryKind, String)> {
    app.channel_history()
        .into_iter()
        .map(|item| (item.kind, item.text))
        .collect()
}

#[test]
fn test_history_lists_what_the_user_typed_to_the_coordinator_among_the_posts() {
    let app = typed_app();
    assert_eq!(
        listed(&app),
        [
            (HistoryKind::Typed, "now ship it".to_string()),
            (HistoryKind::Post, "@WK1 check the footer".to_string()),
            (HistoryKind::Typed, LONG.to_string()),
        ],
        "newest first, and no mail from an agent"
    );
}

#[test]
fn test_a_long_typed_message_shows_its_summary_by_its_prompt_key() {
    let mut app = typed_app();
    app.process_command(UiCommand::Channel(ChannelCommand::SetPostSummaries {
        channel_id: "c1".to_string(),
        summaries: vec![(
            prompt_key(LONG),
            "Footer links open in new tabs".to_string(),
        )],
    }));
    let summary = app.channel_history()[2].summary.clone();
    assert_eq!(summary.as_deref(), Some("Footer links open in new tabs"));
    let rows = render_rows_sized(&mut app, 160, 40).join("\n");
    assert!(rows.contains("Footer links open in new tabs"), "{rows}");
}

/// Click the first cell showing `text` on the screen drawn 160 by 40.
fn click_text(app: &mut crate::App, text: &str) {
    let rows = render_rows_sized(app, 160, 40);
    let y = rows
        .iter()
        .position(|row| row.contains(text))
        .unwrap_or_else(|| panic!("no {text:?} in:\n{}", rows.join("\n")));
    let x = char_column(&rows[y], text);
    let at = (u16::try_from(x).unwrap(), u16::try_from(y).unwrap());
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(app, MouseEventKind::Up(MouseButton::Left), at);
}

#[test]
fn test_a_click_on_a_typed_message_jumps_the_chat_back_to_it() {
    let mut app = typed_app();
    let rows = render_rows_sized(&mut app, 160, 40);
    assert!(rows.iter().any(|row| row.contains("note 79")), "at its end");

    // The oldest, far back in the chat, is the last item.
    click_text(&mut app, "Please make every link");
    assert!(app.chat_jumping());
    let rows = render_rows_sized(&mut app, 160, 40);
    let screen = rows.join("\n");
    assert!(!screen.contains("note 79"), "scrolled back:\n{screen}");
    assert!(screen.contains("Please make every link"), "{screen}");
    assert!(app.chat_flash().is_some(), "and lit");
}

#[test]
fn test_a_members_chat_keeps_the_typed_messages_listed() {
    let mut app = typed_app();
    app.process_command(UiCommand::SetActiveAgent("wk".to_string()));
    assert!(app.member_chat().is_some());
    assert_eq!(
        listed(&app).len(),
        3,
        "read from the coordinator's held chat"
    );
    click_text(&mut app, "Please make every link");
    assert!(app.chat_jumping(), "the jump waits for the channel's chat");
}

/// The harness's notices in the coordinator's chat: a merge queue notice,
/// and a turn that folded a failed merge's notice with an inbox reply.
fn notices() -> Vec<MessageData> {
    use aura_ui::inbox::HARNESS_LABEL;
    use aura_ui::notice::QUEUE_CHANGES;
    let queue = format!(
        "{HARNESS_LABEL}{QUEUE_CHANGES}\n- q7 landed: #41 aura/footer-wk1 (merge 1234abcd)\n\
         <queue_landed branch=\"aura/footer-wk1\" merge=\"1234abcd\"/>\n\n\
         Nothing here needs an answer."
    );
    let folded = format!(
        "{HARNESS_LABEL}The merge queue could not merge your push of `aura/tabs` into main: \
         tests failed\n\nFix it on this same branch.\n\n\
         WK1: Tabs\n(inbox reply 4 from WK1, Tabs)\nPushed again."
    );
    vec![
        at(MessageRole::User, &queue, 5_000),
        at(MessageRole::Assistant, "Footer landed.", 5_500),
        at(MessageRole::User, &folded, 6_000),
    ]
}

#[test]
fn test_harness_notices_are_neither_listed_nor_counted_as_typed() {
    let mut app = typed_app_with(notices());
    assert_eq!(
        listed(&app),
        [
            (HistoryKind::Typed, "now ship it".to_string()),
            (HistoryKind::Post, "@WK1 check the footer".to_string()),
            (HistoryKind::Typed, LONG.to_string()),
        ],
        "only what the user typed, the notices and the folded turn left out"
    );
    let rows = render_rows_sized(&mut app, 160, 40).join("\n");
    // The panel cuts the detail row: `01-02 12:53 · to the coordina…`.
    assert_eq!(rows.matches("· to the coordina").count(), 2, "{rows}");
    assert_eq!(rows.matches("· to members").count(), 1, "{rows}");
    for raw in [
        "Harness notice",
        "Merge queue changes since",
        "Nothing here needs",
    ] {
        assert!(!rows.contains(raw), "{raw} drawn in:\n{rows}");
    }
}
