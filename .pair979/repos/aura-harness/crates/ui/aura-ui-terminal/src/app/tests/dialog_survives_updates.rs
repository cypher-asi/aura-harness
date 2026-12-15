//! A dialog is the user's until they close it: what a busy channel sends
//! while one is open (posts, members, queue notices, other agents' turns)
//! leaves it open, with what was typed and where the cursor is.

use super::*;
use crate::events::{
    ChannelCommand, ChannelPostAuthor, ChannelPostView, ChannelSummary, MergeEntryView,
    MergeQueueView,
};

/// Right-click `#zode`'s row and run "Edit channel", the first item.
fn open_edit_form(app: &mut App) {
    right_click_on_where(app, "#  zode", |row| !row.contains("Zode release"));
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.state(), AppState::Form);
}

/// `#zode` as [`app_with_projects_channel`] lists it, with `members`.
fn zode_with(members: &[(&str, &str)], title: &str) -> ChannelSummary {
    ChannelSummary {
        title: title.to_string(),
        description: "Ship the zode crate".to_string(),
        project: Some(project_view("p2", "beta")),
        members: members.iter().map(|(id, name)| agent(id, name)).collect(),
        ..zode("aa")
    }
}

fn post_view(seq: u64, text: &str) -> ChannelPostView {
    ChannelPostView {
        seq,
        author: ChannelPostAuthor::User,
        text: text.to_string(),
        at_ms: 1_704_200_000_000 + seq * 1000,
        ..ChannelPostView::default()
    }
}

fn post(seq: u64, text: &str) -> UiCommand {
    UiCommand::Channel(ChannelCommand::Post {
        channel_id: "c1".to_string(),
        post: post_view(seq, text),
    })
}

fn queue(entries: usize) -> UiCommand {
    let entries = (0..entries)
        .map(|n| MergeEntryView {
            id: format!("q{n}"),
            branch: format!("aura/merge-{n:02}"),
            queued_at: "2024-01-02T10:00:00Z".to_string(),
            ..MergeEntryView::default()
        })
        .collect();
    UiCommand::Channel(ChannelCommand::SetMergeQueue {
        channel_id: "c1".to_string(),
        queue: MergeQueueView {
            target: "main".to_string(),
            entries,
            ..MergeQueueView::default()
        },
    })
}

/// What an active channel sends in a few seconds: new members, a
/// changed title, posts, queue notices, the agents' lists and turns, the
/// session switching agents and notices, then [`session_traffic`].
fn busy_channel_traffic() -> Vec<UiCommand> {
    let member = |id: &str, text: &str| UiCommand::ForAgent {
        agent_id: id.to_string(),
        command: Box::new(UiCommand::ShowMessage(MessageData::new(
            MessageRole::Assistant,
            text,
        ))),
    };
    vec![
        UiCommand::SetChannels(vec![zode_with(
            &[("aa", "Coordinator"), ("bb", "Researcher")],
            "Zode release",
        )]),
        post(1, "@bb take the parser"),
        UiCommand::Channel(ChannelCommand::SetPosts {
            channel_id: "c1".to_string(),
            posts: (1..=3).map(|n| post_view(n, "hi")).collect(),
        }),
        queue(1),
        queue(3),
        UiCommand::SetAgents(vec![
            agent("aa", "Terminal Agent"),
            agent("bb", "Researcher"),
            agent("cc", "Scout"),
        ]),
        alpha_and_beta(),
        member("aa", "working on it"),
        member("bb", "parser done"),
        UiCommand::SetActiveAgent("bb".to_string()),
        UiCommand::SetActiveAgent("aa".to_string()),
        UiCommand::StartStreaming,
        UiCommand::AppendText("thinking out loud".to_string()),
        UiCommand::FinishStreaming,
        UiCommand::Complete,
        UiCommand::ShowWarning("merge q1 failed its checks".to_string()),
        UiCommand::ShowSuccess("merged q0".to_string()),
        UiCommand::ShowError("a member stopped".to_string()),
        UiCommand::SetChannels(vec![zode_with(
            &[("aa", "Coordinator")],
            "Zode release by someone else",
        )]),
        post(2, "@aa shipped"),
        queue(0),
    ]
    .into_iter()
    .chain(session_traffic())
    .collect()
}

/// What else the session sends while agents work, for the agent on
/// screen and addressed to a member.
fn session_traffic() -> Vec<UiCommand> {
    let plain = || {
        vec![
            UiCommand::TurnStarted { prompt: None },
            UiCommand::SetStatus("Working".to_string()),
            UiCommand::SetQueue(Vec::new()),
            UiCommand::SetTodos(Vec::new()),
            UiCommand::SetJobs(Vec::new()),
            UiCommand::SetContext(crate::events::ContextView::default()),
            UiCommand::LoadConversation(vec![MessageData::new(MessageRole::User, "hello")]),
            UiCommand::ChatReady,
            UiCommand::SetPlan(Some(crate::events::PlanView::default())),
            UiCommand::SetPlans(Vec::new()),
            UiCommand::SetTasks(Vec::new()),
            UiCommand::SetRecords(Vec::new()),
            UiCommand::Complete,
        ]
    };
    let mut commands = plain();
    for command in plain() {
        commands.push(UiCommand::ForAgent {
            agent_id: "bb".to_string(),
            command: Box::new(command),
        });
    }
    commands.extend([
        UiCommand::RequestApproval {
            id: "aa:t1".to_string(),
            tool: "run_command".to_string(),
            description: "cargo test".to_string(),
            always: String::new(),
        },
        UiCommand::CloseApproval("aa:t1".to_string()),
        UiCommand::AddMail(crate::events::MailView::default()),
        UiCommand::SetProcesses(Vec::new()),
        UiCommand::SetArchivedAgents(Vec::new()),
        UiCommand::SetAgentDefinitions(Vec::new()),
        UiCommand::SetHost(Box::default()),
        UiCommand::SetRepo(Box::default()),
        UiCommand::StartupDone,
    ]);
    commands
}

/// Send every command of [`busy_channel_traffic`], drawing and ticking
/// between them as the event loop does, and check after each that
/// `dialog` is still the one open.
fn replay_traffic(app: &mut App, dialog: Dialog) {
    for command in busy_channel_traffic() {
        let name = format!("{command:?}");
        app.process_command(command);
        app.tick_after_input();
        drawn_text(app);
        assert_eq!(app.dialog(), Some(dialog), "after {name}");
    }
}

#[test]
fn test_the_edit_channel_form_stays_open_through_a_busy_channel() {
    use super::super::channel_form::ChannelField;
    let (mut app, _rx) = app_with_projects_channel();
    open_edit_form(&mut app);
    type_keys(&mut app, " 2");
    app.handle_key(key(KeyCode::Left));
    let before = app.open_form().cloned().expect("the form is open");

    replay_traffic(&mut app, Dialog::Form);

    assert_eq!(app.dialog(), Some(Dialog::Form), "still open");
    let after = app.open_form().expect("the form is open");
    assert_eq!(after.kind, before.kind, "fields, text and cursor kept");
    assert_eq!(after.modal, before.modal, "focus kept");
    let form = app.channel_form().expect("the channel form");
    assert_eq!(form.text(ChannelField::Title), "Zode release 2");
    assert!(drawn_text(&mut app).contains(" EDIT #zode "));

    // It still edits where the cursor was left, and Esc still closes it.
    type_keys(&mut app, "x");
    let form = app.channel_form().expect("the channel form");
    assert_eq!(form.text(ChannelField::Title), "Zode release x2");
    app.handle_key(key(KeyCode::Esc));
    assert!(app.modal().is_none());
}

/// What opens a dialog on [`app_with_projects_channel`], and the dialog.
type Opener = (&'static str, Dialog, fn(&mut App));

fn local_model() -> UiCommand {
    UiCommand::SetModels {
        options: vec![ModelOptionView {
            id: "local/qwen3:4b".to_string(),
            label: "qwen3:4b".to_string(),
            local: true,
            installed: true,
            group: "Local (no login)".to_string(),
            provider: None,
            available: true,
            context_window: Some(32_768),
        }],
        current: "local/qwen3:4b".to_string(),
        route: None,
        user: None,
        account: None,
        linked: Vec::new(),
        plans: Vec::new(),
        thinking: None,
    }
}

/// Every dialog a test can open without a chat image or plan card.
const OPENERS: [Opener; 9] = [
    ("help", Dialog::Help, |app| app.open_dialog(Dialog::Help)),
    ("model selector", Dialog::ModelSelector, |app| {
        app.process_command(local_model());
        app.open_model_selector();
    }),
    (
        "folder browser",
        Dialog::FolderPicker,
        App::browse_new_project,
    ),
    ("project info", Dialog::ProjectInfo, |app| {
        app.show_project_info("p1");
    }),
    ("new channel", Dialog::Form, App::start_new_channel),
    ("edit channel", Dialog::Form, open_edit_form),
    ("new project", Dialog::Form, App::prompt_new_project),
    ("context", Dialog::Context, App::open_context_panel),
    ("queue entry", Dialog::MergeEntry, |app| {
        app.process_command(queue(1));
        app.open_entry_modal("q0");
    }),
];

#[test]
fn test_every_dialog_stays_open_through_a_busy_channel() {
    for (name, dialog, open) in OPENERS {
        let (mut app, _rx) = app_with_projects_channel();
        open(&mut app);
        assert_eq!(app.dialog(), Some(dialog), "{name} opens");
        let form = app.open_form().map(|open| open.kind.clone());
        replay_traffic(&mut app, dialog);
        let kept = app.open_form().map(|open| open.kind.clone());
        assert_eq!(kept, form, "{name} keeps what it holds");
    }
}

#[test]
fn test_a_model_ready_after_its_sign_in_leaves_an_open_form_alone() {
    let (mut app, mut rx) = app_with_models(Some("alice"));
    app.handle_command("/model claude/claude-sonnet-4-6");
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::LinkSubscription { .. })
    ));
    app.start_new_channel();
    type_keys(&mut app, "release");
    let before = app.open_form().cloned().expect("the form is open");

    let options = app
        .models()
        .iter()
        .cloned()
        .map(|m| ModelOptionView {
            available: true,
            ..m
        })
        .collect();
    app.process_command(UiCommand::SetModels {
        options,
        current: "local/qwen3:4b".to_string(),
        route: None,
        user: Some("alice".to_string()),
        account: None,
        linked: Vec::new(),
        plans: Vec::new(),
        thinking: None,
    });

    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::SelectModel(id)) if id == "claude/claude-sonnet-4-6"
    ));
    assert_eq!(app.dialog(), Some(Dialog::Form), "the form stays open");
    assert_eq!(app.open_form(), Some(&before), "with what was typed");
}

#[test]
fn test_a_channels_menu_stays_open_through_a_busy_channel() {
    let (mut app, _rx) = app_with_projects_channel();
    right_click_on_where(&mut app, "#  zode", |row| !row.contains("Zode release"));
    let items = menu_items(&app);
    assert!(!items.is_empty(), "the menu opened");
    for command in busy_channel_traffic() {
        let name = format!("{command:?}");
        app.process_command(command);
        app.tick_after_input();
        drawn_text(&mut app);
        assert_eq!(menu_items(&app), items, "after {name}");
    }
}
