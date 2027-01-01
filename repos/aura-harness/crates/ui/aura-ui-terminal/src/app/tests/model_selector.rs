use super::*;

fn available(models: &[ModelOptionView]) -> Vec<ModelOptionView> {
    models
        .iter()
        .cloned()
        .map(|m| ModelOptionView {
            available: true,
            ..m
        })
        .collect()
}

#[test]
fn test_unlinked_plan_pick_starts_link_then_selects() {
    let (mut app, mut rx) = app_with_models(Some("alice"));
    app.handle_command("/model claude/claude-sonnet-4-6");
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::LinkSubscription { provider, paste: false }) if provider == "claude"
    ));

    app.process_command(UiCommand::SetModels {
        options: available(app.models()),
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
}

#[test]
fn grok_code_prompt_masks_paste_and_cancels_without_sending_chat() {
    let (mut app, mut rx) = app_with_models(None);
    app.handle_paste("original draft");
    for key_code in [KeyCode::Enter, KeyCode::Esc] {
        app.process_command(UiCommand::PromptLinkCode {
            provider: "Grok".into(),
        });
        app.paste_clipboard(Ok(crate::clipboard::Clipboard::Text("demo-code".into())));
        assert!(app.on_plans_page());
        assert_eq!(app.input(), "original draft");
        assert!(!format!("{:?}", app.pending.grok).contains("demo-code"));
        app.handle_key(key(key_code));
        let Ok(UiEvent::LinkCode(code)) = rx.try_recv() else {
            panic!("expected link input")
        };
        assert_eq!(
            code,
            if key_code == KeyCode::Enter {
                "demo-code"
            } else {
                ""
            }
        );
        app.process_command(UiCommand::GrokLinkResult(Ok(())));
        app.process_command(UiCommand::EndLink);
        app.handle_paste("late-code");
        assert_eq!(app.input(), "original draft");
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn test_failed_link_drops_pending_model() {
    let (mut app, mut rx) = app_with_models(Some("alice"));
    app.handle_command("/model claude/claude-sonnet-4-6");
    let _ = rx.try_recv();
    app.process_command(UiCommand::PromptLinkCode {
        provider: "Claude".to_string(),
    });
    assert_eq!(app.state(), AppState::LinkCode);
    app.process_command(UiCommand::EndLink);
    assert_eq!(app.state(), AppState::Idle);

    app.process_command(UiCommand::SetModels {
        options: available(app.models()),
        current: "local/qwen3:4b".to_string(),
        route: None,
        user: Some("alice".to_string()),
        account: None,
        linked: Vec::new(),
        plans: Vec::new(),
        thinking: None,
    });
    assert!(rx.try_recv().is_err());
}

#[test]
fn test_login_and_logout_take_a_provider() {
    let (mut app, mut rx) = app_with_models(None);
    app.handle_command("/login chatgpt paste");
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::LinkSubscription { provider, paste: true }) if provider == "chatgpt"
    ));
    app.handle_command("/logout anthropic");
    assert!(matches!(rx.try_recv(), Ok(UiEvent::Unlink(p)) if p == "claude"));
    app.handle_command("/logout claude  b@x.com ");
    assert!(matches!(rx.try_recv(), Ok(UiEvent::Unlink(p)) if p == "claude b@x.com"));
    app.handle_command("/logout");
    assert!(matches!(rx.try_recv(), Ok(UiEvent::Logout)));
    app.handle_command("/login");
    assert_eq!(app.state(), AppState::LoginEmail);
}

#[test]
fn test_model_command_opens_selector_on_current() {
    let (mut app, _rx) = app_with_models(None);
    app.handle_command("/model");
    assert_eq!(app.state(), AppState::SelectingModel);
    assert_eq!(app.model_picker().cursor(), 0);

    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.state(), AppState::Idle);
}

#[test]
fn test_selector_enter_emits_select_model() {
    let (mut app, mut rx) = app_with_models(Some("alice"));
    app.handle_command("/model");
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter));

    assert_eq!(app.state(), AppState::Idle);
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::SelectModel(id)) if id == "aura-claude-sonnet-4-6"
    ));
}

#[test]
fn test_selector_typing_filters_and_esc_clears_before_closing() {
    let (mut app, mut rx) = app_with_models(Some("alice"));
    app.handle_command("/model");
    for c in "sonnet".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    assert_eq!(app.model_picker().filter(), "sonnet");
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.state(), AppState::SelectingModel);
    assert_eq!(app.model_picker().filter(), "");

    for c in "zzz".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(
        app.state(),
        AppState::SelectingModel,
        "no match keeps it open"
    );
    for _ in 0..3 {
        app.handle_key(key(KeyCode::Backspace));
    }
    for c in "sonnet".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.state(), AppState::Idle);
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::SelectModel(id)) if id == "aura-claude-sonnet-4-6"
    ));
}

#[test]
fn test_guest_cloud_pick_starts_login_then_selects() {
    let (mut app, mut rx) = app_with_models(None);
    app.handle_command("/model");
    // Signed-out cloud models live on the Sign-in tab.
    app.handle_key(key(KeyCode::Tab));
    app.handle_key(key(KeyCode::Enter));

    assert_eq!(app.state(), AppState::LoginEmail);
    assert!(rx.try_recv().is_err());

    app.process_command(UiCommand::SetModels {
        options: available(app.models()),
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
        Ok(UiEvent::SelectModel(id)) if id == "aura-claude-sonnet-4-6"
    ));
}

#[test]
fn test_cancelled_login_drops_pending_model() {
    let (mut app, mut rx) = app_with_models(None);
    app.handle_command("/model Claude Sonnet 4.6");
    assert_eq!(app.state(), AppState::LoginEmail);
    app.handle_key(key(KeyCode::Esc));

    app.process_command(UiCommand::SetModels {
        options: available(app.models()),
        current: "local/qwen3:4b".to_string(),
        route: None,
        user: Some("alice".to_string()),
        account: None,
        linked: Vec::new(),
        plans: Vec::new(),
        thinking: None,
    });
    assert!(rx.try_recv().is_err());
}

#[test]
fn test_model_command_passes_unlisted_id_through() {
    let (mut app, mut rx) = app_with_models(None);
    app.handle_command("/model local/qwen3:8b");
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::SelectModel(id)) if id == "local/qwen3:8b"
    ));
    assert_eq!(app.state(), AppState::Idle);
}

#[test]
fn test_panel_commands_toggle_visibility() {
    let mut app = App::new();
    assert!(app.record_panel_visible());
    assert!(app.sandbox_panel_visible());
    assert!(app.swarm_panel_visible());

    app.handle_command("/kernel");
    app.handle_command("/files");
    app.handle_command("/agents");
    assert!(!app.record_panel_visible());
    assert!(!app.sandbox_panel_visible());
    assert!(!app.swarm_panel_visible());

    app.handle_command("/record");
    app.handle_command("/files");
    app.handle_command("/agents");
    assert!(app.record_panel_visible());
    assert!(app.sandbox_panel_visible());
    assert!(app.swarm_panel_visible());
}

#[test]
fn test_agents_command_refreshes_when_opened() {
    let (tx, mut rx) = mpsc::channel(10);
    let mut app = App::new().with_event_sender(tx);
    app.handle_command("/agents");
    assert!(rx.try_recv().is_err());
    app.handle_command("/agents");
    assert!(matches!(rx.try_recv(), Ok(UiEvent::RefreshAgents)));
}

/// An app over the sandbox at `dir`, its rows laid out in the side
/// panel from screen row 11.
fn app_with_sandbox_rows(dir: &std::path::Path) -> App {
    let mut app = App::new();
    app.process_command(UiCommand::SetSandboxRoot(dir.to_path_buf()));
    app.areas.sandbox = Some(Rect::new(80, 10, 30, 10));
    app.set_sandbox_rows_area(Rect::new(81, 11, 28, 8), 0);
    app
}

#[test]
fn test_clicking_a_sandbox_directory_folds_it() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), "").unwrap();
    std::fs::write(dir.path().join("notes.md"), "").unwrap();

    let mut app = app_with_sandbox_rows(dir.path());
    click_at(&mut app, (85, 11));
    let names: Vec<&str> = app
        .sandbox()
        .rows()
        .iter()
        .map(|r| r.name.as_str())
        .collect();
    assert_eq!(names, ["src", "lib.rs", "notes.md"]);
    click_at(&mut app, (85, 11));
    assert_eq!(app.sandbox().rows().len(), 2);
}

#[test]
fn test_keys_stay_with_the_input_after_a_click_on_a_panel() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("notes.md"), "").unwrap();

    let mut app = app_with_sandbox_rows(dir.path());
    click_at(&mut app, (85, 11));
    let tree: Vec<String> = app
        .sandbox()
        .rows()
        .iter()
        .map(|r| r.name.clone())
        .collect();

    type_chars(&mut app, "ab");
    app.handle_key(key(KeyCode::Left));
    assert_eq!(app.cursor_pos(), 1);
    app.handle_key(key(KeyCode::Right));
    assert_eq!(app.cursor_pos(), 2);
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT));
    type_chars(&mut app, "c");
    app.handle_key(key(KeyCode::Up));
    assert_eq!(app.cursor_pos(), 1, "Up goes up the input");
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.cursor_pos(), 4, "Down goes down it");
    app.handle_key(key(KeyCode::Tab));
    type_chars(&mut app, "d");
    assert_eq!(app.input(), "ab\ncd", "Tab moves no keys to a panel");

    let after: Vec<String> = app
        .sandbox()
        .rows()
        .iter()
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(after, tree, "the tree took none of them");
    assert_eq!(app.sandbox().selected(), 0);
}

#[test]
fn test_sandbox_refreshes_after_tool_completes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new();
    app.process_command(UiCommand::SetSandboxRoot(dir.path().to_path_buf()));
    assert!(app.sandbox().rows().is_empty());

    std::fs::write(dir.path().join("out.txt"), "").unwrap();
    app.process_command(UiCommand::CompleteTool {
        id: "t1".to_string(),
        result: String::new(),
        success: true,
    });
    assert!(app.sandbox().rows().is_empty(), "read on the next tick");
    app.tick();
    assert_eq!(app.sandbox().rows().len(), 1);
}

#[test]
fn test_notification_types() {
    assert_eq!(NotificationType::Success, NotificationType::Success);
    assert_ne!(NotificationType::Success, NotificationType::Warning);
    assert_ne!(NotificationType::Warning, NotificationType::Error);
}

#[test]
fn model_fallback_asks_for_the_plan_limit_fallback() {
    let (mut app, mut rx) = app_with_models(Some("alice"));
    app.handle_command("/model fallback zos");
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::SetPlanFallback(Some(value))) if value == "zos"
    ));
    app.handle_command("/model fallback");
    assert!(matches!(rx.try_recv(), Ok(UiEvent::SetPlanFallback(None))));
    app.handle_command("/model Fallback  off ");
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::SetPlanFallback(Some(value))) if value == "off"
    ));
    app.handle_command("/model fallback default");
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::SetPlanFallback(Some(value))) if value == "default"
    ));
}
