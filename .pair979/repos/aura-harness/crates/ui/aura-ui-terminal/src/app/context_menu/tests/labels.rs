//! Menu labels read as whole words: none ends in `…`, which in a menu
//! only ever marks a label cut because the window is too narrow.

use super::*;
use crate::app::apps::vault::VaultPick;
use crate::app::context_menu::{ContextMenu, MenuItem, MenuTarget};
use crate::app::PowerItem;
use ratatui::layout::Position;

/// Every item a context menu can hold, but a dropdown's choices and a
/// queue entry's actions, which read what they are given.
const ITEMS: &[MenuItem] = &[
    MenuItem::AddAgent,
    MenuItem::AddNode,
    MenuItem::Info,
    MenuItem::Fold,
    MenuItem::Open,
    MenuItem::Archive,
    MenuItem::MoveToWorkspace,
    MenuItem::RemoveProject,
    MenuItem::Restore,
    MenuItem::EditChannel,
    MenuItem::ArchiveChannel,
    MenuItem::MoveToGroup,
    MenuItem::RemoveFromGroup,
    MenuItem::NewGroup,
    MenuItem::RemoveGroup,
    MenuItem::Connect,
    MenuItem::Settings,
    MenuItem::Test,
    MenuItem::Disconnect,
    MenuItem::Rename,
    MenuItem::Duplicate,
    MenuItem::Enable,
    MenuItem::RunNow,
    MenuItem::Delete,
    MenuItem::Start,
    MenuItem::Edit,
    MenuItem::Reload,
    MenuItem::StopBench,
    MenuItem::Stop,
    MenuItem::OpenAgent,
    MenuItem::ShowLog,
    MenuItem::Kill,
    MenuItem::OpenPage,
    MenuItem::OpenCommitPage,
    MenuItem::OpenPlan,
    MenuItem::GoToTask,
    MenuItem::OpenInGraph,
    MenuItem::OpenChat,
    MenuItem::VaultAdd,
    MenuItem::VaultRotate,
    MenuItem::VaultAccess,
    MenuItem::VaultCloud,
    MenuItem::VaultAudit,
    MenuItem::VaultCopy,
    MenuItem::VaultRekey,
    MenuItem::VaultBack,
    MenuItem::RunLocal,
    MenuItem::RunCloud,
    MenuItem::RunnerStatus,
    MenuItem::Cut,
    MenuItem::Copy,
    MenuItem::Paste,
    MenuItem::SelectAll,
];

#[test]
fn no_menu_label_ends_in_an_ellipsis() {
    let app = App::new();
    let targets = [
        MenuTarget::Archived("a1".to_string()),
        MenuTarget::Project("notes".to_string()),
        MenuTarget::CanvasNode("review".to_string()),
    ];
    for target in targets {
        let menu = ContextMenu::new(target, ITEMS.to_vec(), Position::new(0, 0));
        for &item in ITEMS {
            let label = app.menu_label(&menu, item);
            assert!(!label.ends_with('…'), "{item:?} reads {label:?}");
            assert!(!label.is_empty(), "{item:?}");
        }
    }
    for item in PowerItem::ALL {
        assert!(!item.label().ends_with('…'), "{item:?}");
    }
}

#[test]
fn no_vault_submenu_label_ends_in_an_ellipsis() {
    let app = App::new();
    let target = MenuTarget::VaultEntry("OPENAI_API_KEY".to_string());
    let picks = [
        VaultPick::Integrations,
        VaultPick::AllAgents,
        VaultPick::NoAgents,
        VaultPick::Channel("c1".to_string()),
        VaultPick::CloudNever,
        VaultPick::CloudProxy,
        VaultPick::CloudHostBound,
    ];
    for pick in picks {
        let (label, _) = app.vault_pick_label(&pick, &target);
        assert!(!label.ends_with('…'), "{pick:?} reads {label:?}");
    }
}
