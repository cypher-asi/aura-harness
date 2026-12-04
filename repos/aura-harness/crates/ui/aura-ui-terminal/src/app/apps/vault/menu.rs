//! The VAULT screen's menus: the vault's, on the search row's "+", and an
//! entry's. They go through the app's one right-click menu
//! (`context_menu`), their submenus' entries as [`VaultPick`]s.

use super::VaultAsk;
use crate::app::context_menu::{ContextMenu, MenuItem, MenuTarget};
use crate::app::App;
use crate::events::{VaultAction, VaultCloud, VaultKind};
use aura_core_types::Access;
use ratatui::layout::Position;

/// An entry of a vault submenu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VaultPick {
    /// Add an entry of this kind
    Kind(VaultKind),
    /// Ask for the integrations that may use the entry
    Integrations,
    /// Every agent may use it
    AllAgents,
    /// No agent may
    NoAgents,
    /// Let the members of this channel (by id) use it, or stop them
    Channel(String),
    /// Never to cloud machines
    CloudNever,
    /// Through the hub
    CloudProxy,
    /// Ask for the environment variable and hosts
    CloudHostBound,
}

impl App {
    /// Open the vault's menu at `anchor`.
    pub(in crate::app) fn open_vault_menu(&mut self, anchor: Position) -> bool {
        let items = vec![
            MenuItem::VaultAdd,
            MenuItem::VaultAudit,
            MenuItem::VaultRekey,
            MenuItem::VaultBack,
        ];
        self.context_menu = Some(ContextMenu::new(MenuTarget::Vault, items, anchor));
        true
    }

    /// Open entry `index`'s menu at `anchor`.
    pub(in crate::app) fn open_vault_entry_menu(&mut self, index: usize, anchor: Position) -> bool {
        let Some(entry) = self.vault_entries().get(index) else {
            return false;
        };
        let items = vec![
            MenuItem::VaultRotate,
            MenuItem::VaultAccess,
            MenuItem::VaultCloud,
            MenuItem::VaultAudit,
            MenuItem::VaultCopy,
            MenuItem::Delete,
        ];
        let target = MenuTarget::VaultEntry(entry.name.clone());
        self.context_menu = Some(ContextMenu::new(target, items, anchor));
        true
    }

    /// Run `item` of a vault menu opened on `target`.
    pub(in crate::app) fn run_vault_item(&mut self, item: MenuItem, target: MenuTarget) {
        let name = match target {
            MenuTarget::VaultEntry(name) => Some(name),
            _ => None,
        };
        match (item, name) {
            (MenuItem::VaultAudit, name) => self.send_vault(VaultAction::Audit { name }),
            (MenuItem::VaultRekey, None) => self.ask_vault(VaultAsk::ConfirmRekey),
            (MenuItem::VaultBack, None) => self.close_vault(),
            (MenuItem::VaultRotate, Some(name)) => self.ask_rotation(name),
            (MenuItem::VaultCopy, Some(name)) => self.ask_vault(VaultAsk::Copy { name }),
            (MenuItem::Delete, Some(name)) => self.ask_vault(VaultAsk::ConfirmDelete { name }),
            // The rest open submenus.
            _ => {}
        }
    }

    /// What a vault submenu lists for `item`.
    pub(crate) fn vault_submenu(&self, item: MenuItem) -> Vec<VaultPick> {
        match item {
            MenuItem::VaultAdd => VaultKind::ALL.into_iter().map(VaultPick::Kind).collect(),
            MenuItem::VaultAccess => [
                VaultPick::Integrations,
                VaultPick::AllAgents,
                VaultPick::NoAgents,
            ]
            .into_iter()
            .chain(
                self.channels()
                    .iter()
                    .map(|channel| VaultPick::Channel(channel.id.clone())),
            )
            .collect(),
            MenuItem::VaultCloud => vec![
                VaultPick::CloudNever,
                VaultPick::CloudProxy,
                VaultPick::CloudHostBound,
            ],
            _ => Vec::new(),
        }
    }

    /// Run `pick` of the submenu of the menu opened on `target`.
    pub(in crate::app) fn run_vault_pick(&mut self, pick: VaultPick, target: &MenuTarget) {
        let name = match target {
            MenuTarget::VaultEntry(name) => name.clone(),
            _ => {
                if let VaultPick::Kind(kind) = pick {
                    self.ask_vault(VaultAsk::AddName { kind });
                }
                return;
            }
        };
        let access = |access| VaultAction::SetAccess {
            name: name.clone(),
            access,
        };
        let cloud = |cloud| VaultAction::SetCloud {
            name: name.clone(),
            cloud,
        };
        match pick {
            VaultPick::Kind(_) => {}
            VaultPick::Integrations => self.ask_vault_integrations(name),
            VaultPick::AllAgents => self.act_on_vault(access(Access::AllAgents)),
            VaultPick::NoAgents => self.act_on_vault(access(Access::Only {
                agents: Vec::new(),
                channels: Vec::new(),
            })),
            VaultPick::Channel(channel) => {
                let toggled = self.toggled_channel(&name, channel);
                self.act_on_vault(access(toggled));
            }
            VaultPick::CloudNever => self.act_on_vault(cloud(VaultCloud::Never)),
            VaultPick::CloudProxy => self.act_on_vault(cloud(VaultCloud::Proxy)),
            VaultPick::CloudHostBound => self.ask_vault_host_bound(name),
        }
    }

    /// Entry `name`'s access with `channel` let in, or left out when it
    /// was in.
    fn toggled_channel(&self, name: &str, channel: String) -> Access {
        let current = self
            .vault_entry(name)
            .map(|entry| entry.access.clone())
            .unwrap_or_default();
        match current {
            Access::Only {
                agents,
                mut channels,
            } => {
                if let Some(at) = channels.iter().position(|c| *c == channel) {
                    channels.remove(at);
                } else {
                    channels.push(channel);
                }
                Access::Only { agents, channels }
            }
            Access::AllAgents => Access::Only {
                agents: Vec::new(),
                channels: vec![channel],
            },
        }
    }

    /// What `pick` reads in the submenu of the menu on `target`, and a
    /// mark beside it when it is what the entry has now.
    pub(crate) fn vault_pick_label(
        &self,
        pick: &VaultPick,
        target: &MenuTarget,
    ) -> (String, String) {
        let entry = match target {
            MenuTarget::VaultEntry(name) => self.vault_entry(name),
            _ => None,
        };
        let access = entry.map(|entry| &entry.access);
        let cloud = entry.map(|entry| &entry.cloud);
        let (label, on) = match pick {
            VaultPick::Kind(kind) => (kind.label().to_string(), false),
            VaultPick::Integrations => {
                let named = entry.map(|entry| entry.integrations.join(", "));
                return ("Integrations…".to_string(), mark_text(named));
            }
            VaultPick::AllAgents => ("All agents".to_string(), access == Some(&Access::AllAgents)),
            VaultPick::NoAgents => (
                "No agents".to_string(),
                matches!(access, Some(Access::Only { agents, channels }) if agents.is_empty() && channels.is_empty()),
            ),
            VaultPick::Channel(id) => {
                let slug = self
                    .channels()
                    .iter()
                    .find(|channel| channel.id == *id)
                    .map_or(id.as_str(), |channel| channel.slug.as_str());
                (
                    format!("#{slug}"),
                    matches!(access, Some(Access::Only { channels, .. }) if channels.contains(id)),
                )
            }
            VaultPick::CloudNever => ("Never".to_string(), cloud == Some(&VaultCloud::Never)),
            VaultPick::CloudProxy => (
                "Through the hub".to_string(),
                cloud == Some(&VaultCloud::Proxy),
            ),
            VaultPick::CloudHostBound => (
                "Host-bound…".to_string(),
                matches!(cloud, Some(VaultCloud::HostBound { .. })),
            ),
        };
        (
            label,
            if on {
                "  ✓".to_string()
            } else {
                String::new()
            },
        )
    }
}

/// `  text` beside a submenu entry, or nothing for none.
fn mark_text(text: Option<String>) -> String {
    text.filter(|text| !text.is_empty())
        .map(|text| format!("  {text}"))
        .unwrap_or_default()
}
