use super::super::apps::vault::VaultPick;
use super::super::context_menu::MenuItem;
use super::*;
use crate::events::{
    IntegrationNote, IntegrationView, RevealedSecret, VaultAction, VaultAuditRow, VaultAuditView,
    VaultCloud, VaultEntryView, VaultKind, VaultView,
};
use aura_core_types::Access;

// ========================================================================
// VAULT: opening it from INTEGRATIONS, its menus, prompts and the copy
// ========================================================================

fn entry(name: &str, kind: VaultKind) -> VaultEntryView {
    VaultEntryView {
        name: name.to_string(),
        kind,
        integrations: vec!["render-network".to_string()],
        fingerprint: "3f9a0c12".to_string(),
        version: 1,
        ..VaultEntryView::default()
    }
}

fn screen() -> VaultView {
    VaultView {
        persistent: true,
        entries: vec![
            entry("integration.render-network", VaultKind::Token),
            entry("otoy.login", VaultKind::Login),
        ],
        ..VaultView::default()
    }
}

/// INTEGRATIONS in front with the vault open, listing [`screen`].
fn vault_app() -> (App, mpsc::Receiver<UiEvent>) {
    let (tx, mut rx) = mpsc::channel(16);
    let mut app = App::new().with_event_sender(tx);
    app.show_agents_tab(AgentsTab::Integrations);
    let github = IntegrationView {
        id: "github".to_string(),
        name: "GitHub".to_string(),
        ..IntegrationView::default()
    };
    app.process_command(UiCommand::SetIntegrations(vec![github]));
    drawn_text(&mut app);
    while rx.try_recv().is_ok() {}
    app.open_vault();
    app.process_command(UiCommand::SetVault(Box::new(screen())));
    while rx.try_recv().is_ok() {}
    (app, rx)
}

fn sent(rx: &mut mpsc::Receiver<UiEvent>) -> Option<VaultAction> {
    match rx.try_recv() {
        Ok(UiEvent::Vault(action)) => Some(action),
        _ => None,
    }
}

/// The first cell showing `text` on screen.
fn cell_with(app: &mut App, text: &str) -> (u16, u16) {
    let drawn = drawn_text(app);
    let (row, line) = drawn
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains(text))
        .unwrap_or_else(|| panic!("no {text}:\n{drawn}"));
    let column = line[..line.find(text).unwrap()].chars().count();
    (u16::try_from(column).unwrap(), u16::try_from(row).unwrap())
}

fn answer(app: &mut App, text: &str) {
    type_keys(app, text);
    app.handle_key(key(KeyCode::Enter));
}

#[test]
fn test_vault_pinned_under_the_integrations_opens_the_vault() {
    let (tx, mut rx) = mpsc::channel(16);
    let mut app = App::new().with_event_sender(tx);
    app.show_agents_tab(AgentsTab::Integrations);
    app.process_command(UiCommand::SetIntegrations(Vec::new()));
    let at = cell_with(&mut app, "Vault");
    while rx.try_recv().is_ok() {}
    click_at(&mut app, at);
    assert!(app.vault_open());
    assert_eq!(sent(&mut rx), Some(VaultAction::Refresh));
    app.process_command(UiCommand::SetVault(Box::new(screen())));
    let drawn = drawn_text(&mut app);
    assert!(drawn.contains("VAULT"), "{drawn}");
    assert!(drawn.contains("otoy.login"), "{drawn}");
    assert!(drawn.contains("⌕  Search secr"), "{drawn}");
}

#[test]
fn test_an_entrys_menu_and_the_vaults_menu() {
    let (mut app, _rx) = vault_app();
    let at = cell_with(&mut app, "otoy.login");
    click_at(&mut app, at);
    let menu = app.context_menu().expect("a click opens the entry's menu");
    assert_eq!(
        menu.target,
        MenuTarget::VaultEntry("otoy.login".to_string())
    );
    let items = [
        MenuItem::VaultRotate,
        MenuItem::VaultAccess,
        MenuItem::VaultCloud,
        MenuItem::VaultAudit,
        MenuItem::VaultCopy,
        MenuItem::Delete,
    ];
    assert_eq!(menu_items(&app), items);
    assert_eq!(app.selected_vault_entry(), 1);
    app.handle_key(key(KeyCode::Esc));
    drawn_text(&mut app);
    let at = app.list_search_add_cell().expect("the search row's +");
    click_at(&mut app, at);
    assert_eq!(app.state(), AppState::Form, "a click opens NEW SECRET");
    assert!(drawn_text(&mut app).contains("NEW SECRET"));
    app.handle_key(key(KeyCode::Esc));
    drawn_text(&mut app);
    use crossterm::event::{MouseButton, MouseEventKind};
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Right), at.0, at.1));
    let vault = [
        MenuItem::VaultAdd,
        MenuItem::VaultAudit,
        MenuItem::VaultRekey,
        MenuItem::VaultBack,
    ];
    assert_eq!(menu_items(&app), vault);
    app.pick_menu_item(MenuItem::VaultBack);
    assert!(!app.vault_open());
}

#[test]
fn test_new_secret_asks_a_logins_username_and_masks_only_its_value() {
    let (mut app, mut rx) = vault_app();
    app.run_vault_item(MenuItem::VaultAdd, MenuTarget::Vault);
    assert_eq!(app.state(), AppState::Form);
    // Kind is first: API key, Token, then a login.
    app.handle_key(key(KeyCode::Right));
    app.handle_key(key(KeyCode::Right));
    let drawn = drawn_text(&mut app);
    assert!(drawn.contains("‹ Username and password ›"), "{drawn}");
    assert!(drawn.contains("Username"), "a login asks for one:\n{drawn}");
    app.handle_key(key(KeyCode::Tab));
    type_keys(&mut app, "Otoy.Main");
    app.handle_key(key(KeyCode::Tab));
    type_keys(&mut app, "alice");
    app.handle_key(key(KeyCode::Tab));
    type_keys(&mut app, "hunter2");
    let drawn = drawn_text(&mut app);
    assert!(!drawn.contains("hunter2"), "the value is masked:\n{drawn}");
    assert!(drawn.contains("alice"), "the username is not:\n{drawn}");
    app.handle_key(key(KeyCode::Enter));
    let expected = VaultAction::Add {
        name: "otoy.main".to_string(),
        kind: VaultKind::Login,
        username: Some("alice".to_string()),
        secret: "hunter2".to_string(),
    };
    assert_eq!(sent(&mut rx), Some(expected));
    assert_eq!(app.state(), AppState::Idle);
}

#[test]
fn test_copy_value_sends_the_typed_name_and_copies_without_drawing() {
    let (mut app, mut rx) = vault_app();
    app.open_vault_entry_menu(0, ratatui::layout::Position::new(0, 0));
    app.pick_menu_item(MenuItem::VaultCopy);
    answer(&mut app, "integration.render-network");
    let reveal = VaultAction::Reveal {
        name: "integration.render-network".to_string(),
        typed: "integration.render-network".to_string(),
    };
    assert_eq!(sent(&mut rx), Some(reveal));
    app.process_command(UiCommand::CopySecret {
        name: "integration.render-network".to_string(),
        value: RevealedSecret::new("rndr_secret"),
    });
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).expect("backend");
    let frame = terminal
        .draw(|frame| crate::render(frame, &mut app, &crate::Theme::default()))
        .expect("draw");
    let drawn: String = frame.buffer.content().iter().map(|c| c.symbol()).collect();
    assert!(!drawn.contains("rndr_secret"));
    assert_eq!(
        app.take_copy_text(frame.buffer).as_deref(),
        Some("rndr_secret")
    );
}

#[test]
fn test_delete_and_rekey_need_a_y() {
    let (mut app, mut rx) = vault_app();
    app.open_vault_entry_menu(1, ratatui::layout::Position::new(0, 0));
    app.pick_menu_item(MenuItem::Delete);
    answer(&mut app, "n");
    assert_eq!(sent(&mut rx), None, "anything but y cancels");
    app.open_vault_entry_menu(1, ratatui::layout::Position::new(0, 0));
    app.pick_menu_item(MenuItem::Delete);
    answer(&mut app, "y");
    let delete = VaultAction::Delete {
        name: "otoy.login".to_string(),
    };
    assert_eq!(sent(&mut rx), Some(delete));
    app.open_vault_menu(ratatui::layout::Position::new(0, 0));
    app.pick_menu_item(MenuItem::VaultRekey);
    answer(&mut app, "y");
    assert_eq!(sent(&mut rx), Some(VaultAction::Rekey));
}

#[test]
fn test_a_channel_picked_in_access_toggles_it() {
    let (mut app, mut rx) = vault_app();
    let target = MenuTarget::VaultEntry("otoy.login".to_string());
    app.run_vault_pick(VaultPick::Channel("c1".to_string()), &target);
    let only = Access::Only {
        agents: Vec::new(),
        channels: vec!["c1".to_string()],
    };
    let expected = VaultAction::SetAccess {
        name: "otoy.login".to_string(),
        access: only.clone(),
    };
    assert_eq!(sent(&mut rx), Some(expected));
    let mut view = screen();
    view.entries[1].access = only;
    app.process_command(UiCommand::SetVault(Box::new(view)));
    app.run_vault_pick(VaultPick::Channel("c1".to_string()), &target);
    let Some(VaultAction::SetAccess { access, .. }) = sent(&mut rx) else {
        panic!("no access sent");
    };
    assert_eq!(
        access.describe(),
        "no agents",
        "picked again, it is taken out"
    );
}

#[test]
fn test_host_bound_asks_for_the_env_and_hosts() {
    let (mut app, mut rx) = vault_app();
    let target = MenuTarget::VaultEntry("otoy.login".to_string());
    app.run_vault_pick(VaultPick::CloudHostBound, &target);
    answer(&mut app, "RENDER_TRANSFER a.io, b.io");
    let cloud = VaultCloud::HostBound {
        env: "RENDER_TRANSFER".to_string(),
        hosts: vec!["a.io".to_string(), "b.io".to_string()],
    };
    let expected = VaultAction::SetCloud {
        name: "otoy.login".to_string(),
        cloud,
    };
    assert_eq!(sent(&mut rx), Some(expected));
}

#[test]
fn test_the_audit_replaces_the_list_until_vault_is_clicked() {
    let (mut app, mut rx) = vault_app();
    app.open_vault_entry_menu(1, ratatui::layout::Position::new(0, 0));
    app.pick_menu_item(MenuItem::VaultAudit);
    let audit = VaultAction::Audit {
        name: Some("otoy.login".to_string()),
    };
    assert_eq!(sent(&mut rx), Some(audit));
    let mut view = screen();
    view.audit = Some(VaultAuditView {
        name: Some("otoy.login".to_string()),
        rows: vec![VaultAuditRow {
            action: "deny".to_string(),
            name: Some("otoy.login".to_string()),
            principal: "the user".to_string(),
            detail: Some("the name typed to confirm doesn't match".to_string()),
            count: 1,
            ..VaultAuditRow::default()
        }],
    });
    view.note = Some(IntegrationNote {
        text: "audit".to_string(),
        ok: true,
        seq: 1,
    });
    app.process_command(UiCommand::SetVault(Box::new(view)));
    assert!(app.vault_shows_audit());
    let drawn = drawn_text(&mut app);
    assert!(drawn.contains("AUDIT · OTOY"), "{drawn}");
    assert!(drawn.contains("deny otoy.login"), "{drawn}");
    let at = cell_with(&mut app, "‹");
    click_at(&mut app, at);
    assert!(!app.vault_shows_audit());
}
