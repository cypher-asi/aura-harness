//! `/github`: what each form asks of the session, about the open
//! channel's repository.

use super::channel_member_chat::app_in_channel_with_events;
use super::*;
use crate::events::{GithubAction, TargetBranchSource, TargetBranchView};

fn github_events(rx: &mut mpsc::Receiver<UiEvent>) -> Vec<GithubAction> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            UiEvent::Github(action) => Some(action),
            _ => None,
        })
        .collect()
}

/// `#zode` open, its project on `o/zode`, its queue landing on `trunk`.
fn app_in_repo_channel() -> (tempfile::TempDir, App, mpsc::Receiver<UiEvent>) {
    let (dir, mut app, rx) = app_in_channel_with_events("co");
    let mut channel = app.open_channel().cloned().unwrap();
    channel.project = Some(crate::events::ChannelProjectView {
        github: Some("o/zode".to_string()),
        ..super::support::project_view("p1", "zode")
    });
    channel.target = Some(TargetBranchView {
        branch: "trunk".to_string(),
        source: TargetBranchSource::default(),
        setting: None,
        note: None,
    });
    app.process_command(UiCommand::SetChannels(vec![channel]));
    (dir, app, rx)
}

#[test]
fn github_without_a_channel_asks_for_status_of_no_named_repo() {
    let (tx, mut rx) = mpsc::channel(10);
    let mut app = App::new().with_event_sender(tx);
    for typed in ["/github", "/github status", "/GitHub STATUS"] {
        app.handle_command(typed);
    }
    assert_eq!(
        github_events(&mut rx),
        vec![GithubAction::Status { repo: None }; 3]
    );
}

#[test]
fn github_connect_and_protect_name_the_open_channels_repo_and_queue_target() {
    let (_dir, mut app, mut rx) = app_in_repo_channel();
    let repo = Some("o/zode".to_string());
    app.handle_command("/github connect");
    app.handle_command("/github protect");
    app.handle_command("/github protect release");
    app.handle_command("/github disconnect");
    assert_eq!(
        github_events(&mut rx),
        vec![
            GithubAction::Connect { repo: repo.clone() },
            GithubAction::Protect {
                repo: repo.clone(),
                branch: Some("trunk".to_string()),
            },
            GithubAction::Protect {
                repo,
                branch: Some("release".to_string()),
            },
            GithubAction::Disconnect,
        ]
    );
}

#[test]
fn github_protect_in_a_channel_without_a_target_leaves_the_branch_to_the_session() {
    let (_dir, mut app, mut rx) = app_in_channel_with_events("co");
    app.handle_command("/github protect");
    assert_eq!(
        github_events(&mut rx),
        vec![GithubAction::Protect {
            repo: None,
            branch: None
        }]
    );
}

#[test]
fn github_with_an_unknown_form_warns_with_its_usage_and_asks_nothing() {
    let (tx, mut rx) = mpsc::channel(10);
    let mut app = App::new().with_event_sender(tx);
    for typed in ["/github link", "/github protect a b", "/github connect now"] {
        app.handle_command(typed);
        let toast = app.notifications.current().map(|(text, _)| text.clone());
        assert!(
            toast.is_some_and(|text| text.starts_with("Usage: /github")),
            "{typed}"
        );
    }
    assert!(github_events(&mut rx).is_empty());
}

#[test]
fn github_is_in_the_slash_menu() {
    let mut app = App::new();
    type_chars(&mut app, "/githu");
    let names: Vec<&str> = app.slash_matches().iter().map(|c| c.name).collect();
    assert_eq!(names, ["github"]);
}
