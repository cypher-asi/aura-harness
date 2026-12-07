use super::*;
use crate::events::ChannelCommand;

#[test]
fn resolved_mentions_are_byte_ranges_for_complete_tokens() {
    let (dir, mut app) = app_in_channel("co");
    std::fs::write(dir.path().join("Makefile"), "").unwrap();
    let text = "é @re36, x@SUB2 @RE @Coordinator!\n@Makefile @missing.rs end";
    app.handle_paste(text);
    let tokens: Vec<_> = app
        .resolved_input_mentions(text)
        .into_iter()
        .map(|r| &text[r])
        .collect();
    assert_eq!(tokens, ["@re36", "@Coordinator", "@Makefile"]);

    let (_dir, app) = app_in_channel("re");
    assert!(app.resolved_input_mentions("@coordinator @RE36").is_empty());
}

#[test]
fn test_at_in_a_coordinator_chat_lists_members_before_files() {
    let (_dir, mut app) = app_in_channel("co");
    type_keys(&mut app, "ask @");
    let paths = mention_paths(&app);
    assert_eq!(paths[..3], ["CO1", "RE36", "SUB2"], "{paths:?}");
    assert!(paths[3..].contains(&"src/main.rs".to_string()), "{paths:?}");
    let roles: Vec<_> = app
        .mention_matches()
        .iter()
        .filter_map(|candidate| candidate.member.as_ref().map(|member| member.role))
        .collect();
    assert_eq!(roles, ["coordinator", "agent", "subagent"]);

    type_keys(&mut app, "rev");
    assert_eq!(mention_paths(&app), ["RE36"], "names match too");
    app.handle_key(KeyEvent::from(KeyCode::Enter));
    assert_eq!(app.input(), "ask @RE36 ");
    assert!(app.mention_matches().is_empty(), "inserting closes it");
}

#[test]
fn test_at_matches_member_codes_ignoring_case_and_tab_finishes_them() {
    let (_dir, mut app) = app_in_channel("co");
    type_keys(&mut app, "@sub");
    assert_eq!(mention_paths(&app), ["SUB2"]);
    app.handle_key(KeyEvent::from(KeyCode::Tab));
    assert_eq!(app.input(), "@SUB2 ");
}

#[test]
fn test_at_outside_a_coordinator_chat_lists_only_files() {
    let (_dir, mut app) = app_in_channel("re");
    type_keys(&mut app, "@");
    let matches = app.mention_matches();
    assert!(!matches.is_empty());
    assert!(
        matches.iter().all(|candidate| candidate.member.is_none()),
        "{matches:?}"
    );

    app.switch_app(AgentsTab::Projects);
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    app.process_command(UiCommand::SetSandboxRoot(_dir.path().to_path_buf()));
    app.input.text.clear();
    app.input.cursor_pos = 0;
    type_keys(&mut app, "@RE");
    assert_eq!(mention_paths(&app), ["README.md"]);
}

#[test]
fn test_the_chat_bar_shows_chat_terminal_and_swarm_without_a_channel_tag() {
    let (_dir, app) = app_in_channel("co");
    assert_eq!(app.app_chat_title(), Some((None, String::new())));
    let tabs: Vec<_> = app
        .chat_tab_layout(80)
        .cells
        .iter()
        .map(|cell| cell.tab)
        .collect();
    assert_eq!(tabs, [ChatTab::Chat, ChatTab::Terminal, ChatTab::Swarm]);
}

#[test]
fn test_coordinator_chat_shows_the_channel_posts() {
    use crate::events::{ChannelPostAuthor, ChannelPostView};
    let (_dir, mut app) = app_in_channel("co");
    assert!(app.pane_is_empty());
    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".to_string(),
        posts: vec![ChannelPostView {
            seq: 1,
            author: ChannelPostAuthor::User,
            text: "@RE36 look".to_string(),
            at_ms: 1,
            ..ChannelPostView::default()
        }],
    }));
    assert_eq!(app.channel_posts("c1").len(), 1);
    assert!(!app.pane_is_empty(), "the posts fill the chat");
    let ((_, posts), _, _) = app.chat_line_cache();
    assert_eq!(posts.len(), 1);

    app.process_command(UiCommand::SetActiveAgent("re".to_string()));
    let ((_, posts), _, _) = app.chat_line_cache();
    assert!(posts.is_empty(), "only the coordinator's chat shows them");
}

#[test]
fn test_messages_to_members_route_past_the_coordinator() {
    let (_dir, app) = app_in_channel("co");
    assert_eq!(
        app.routed_members("@re36, look and ask @SUB2 too @RE36"),
        Some(vec!["RE36".to_string(), "SUB2".to_string()])
    );
    assert_eq!(app.routed_members("@RE36 and @coordinator"), None);
    assert_eq!(app.routed_members("@RE36 and @CO1"), None);
    assert_eq!(app.routed_members("look at @src/main.rs"), None);
    let (_dir, app) = app_in_channel("re");
    assert_eq!(
        app.routed_members("@SUB2 hi"),
        None,
        "not a coordinator chat"
    );
}

#[test]
fn test_a_message_to_members_does_not_wait_on_the_coordinator() {
    let (_dir, mut app) = app_in_channel("co");
    type_keys(&mut app, "@RE36 look");
    app.handle_key(KeyEvent::from(KeyCode::Enter));
    assert_ne!(app.state(), AppState::Processing);
    assert!(app.pending.just_queued.is_none());
    assert!(
        app.notifications
            .current()
            .is_some_and(|(text, _)| text == "Sent to RE36"),
        "{:?}",
        app.notifications.current()
    );
}
