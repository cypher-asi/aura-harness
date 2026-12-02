//! What the VAULT screen asks for in the input: a new entry's name,
//! username and value, a rotation's, the integrations or host-bound
//! delivery of an entry, the name typed to copy a value, and `y` before
//! a delete or a rekey. Values are masked as they are typed; they go only
//! into the [`VaultAction`] sent.

use crate::app::App;
use crate::events::{VaultAction, VaultCloud, VaultKind};

/// A question of the VAULT screen, asked in the input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VaultAsk {
    /// A new entry's name
    AddName { kind: VaultKind },
    /// A new login's username
    AddUsername { kind: VaultKind, name: String },
    /// A new entry's value; masked
    AddSecret {
        kind: VaultKind,
        name: String,
        username: Option<String>,
    },
    /// A login's new username, before its password
    RotateUsername { name: String },
    /// An entry's new value; masked
    RotateSecret {
        name: String,
        username: Option<String>,
    },
    /// The integrations that may use an entry, comma-separated
    Integrations { name: String },
    /// `ENV host,host` for host-bound delivery
    HostBound { name: String },
    /// The entry's name, typed to copy its value
    Copy { name: String },
    /// `y` to delete an entry
    ConfirmDelete { name: String },
    /// `y` to replace the vault key
    ConfirmRekey,
}

impl VaultAsk {
    /// The input's prompt.
    pub(crate) fn prompt(&self) -> String {
        match self {
            Self::AddName { kind } => format!("New {} name (a-z 0-9 . _ -): ", kind.label()),
            Self::AddUsername { name, .. } | Self::RotateUsername { name } => {
                format!("{name} username: ")
            }
            Self::AddSecret { name, .. } | Self::RotateSecret { name, .. } => {
                format!("{name} value: ")
            }
            Self::Integrations { name } => {
                format!("Integrations that may use {name} (comma-separated): ")
            }
            Self::HostBound { name } => format!("{name} env and hosts (ENV host,host): "),
            Self::Copy { name } => format!("Type {name} to copy its value: "),
            Self::ConfirmDelete { name } => format!("Delete {name}? y to confirm: "),
            Self::ConfirmRekey => {
                "Rekey the vault? Older copies of every value become unreadable. y to confirm: "
                    .to_string()
            }
        }
    }

    /// Whether the input holds a value, drawn masked.
    pub(crate) const fn is_secret(&self) -> bool {
        matches!(self, Self::AddSecret { .. } | Self::RotateSecret { .. })
    }
}

impl App {
    /// Ask `ask` in the input, empty.
    pub(in crate::app) fn ask_vault(&mut self, ask: VaultAsk) {
        self.ask_vault_with(ask, String::new());
    }

    /// Ask `ask` in the input, holding `text` to edit.
    fn ask_vault_with(&mut self, ask: VaultAsk, text: String) {
        self.ask_integration_vault(ask);
        self.input.cursor_pos = text.len();
        self.input.text = text;
    }

    /// Ask for entry `name`'s new value, a login's username first.
    pub(in crate::app) fn ask_rotation(&mut self, name: String) {
        let login = self
            .vault_entry(&name)
            .is_some_and(|entry| entry.kind == VaultKind::Login);
        if login {
            self.ask_vault(VaultAsk::RotateUsername { name });
        } else {
            self.ask_vault(VaultAsk::RotateSecret {
                name,
                username: None,
            });
        }
    }

    /// Ask for the integrations that may use `name`, its current ones
    /// in the input.
    pub(in crate::app) fn ask_vault_integrations(&mut self, name: String) {
        let current = self
            .vault_entry(&name)
            .map(|entry| entry.integrations.join(", "))
            .unwrap_or_default();
        self.ask_vault_with(VaultAsk::Integrations { name }, current);
    }

    /// Ask for `name`'s environment variable and hosts, its current ones
    /// in the input.
    pub(in crate::app) fn ask_vault_host_bound(&mut self, name: String) {
        let current = match self.vault_entry(&name).map(|entry| &entry.cloud) {
            Some(VaultCloud::HostBound { env, hosts }) => format!("{env} {}", hosts.join(",")),
            _ => String::new(),
        };
        self.ask_vault_with(VaultAsk::HostBound { name }, current);
    }

    /// The answer `value` to `ask`: the next question, or the action.
    pub(in crate::app) fn submit_vault_input(&mut self, ask: VaultAsk, value: String) {
        let trimmed = value.trim().to_string();
        match ask {
            VaultAsk::AddName { kind } if !trimmed.is_empty() => {
                let name = trimmed;
                self.ask_vault(if kind == VaultKind::Login {
                    VaultAsk::AddUsername { kind, name }
                } else {
                    VaultAsk::AddSecret {
                        kind,
                        name,
                        username: None,
                    }
                });
            }
            VaultAsk::AddUsername { kind, name } if !trimmed.is_empty() => {
                self.ask_vault(VaultAsk::AddSecret {
                    kind,
                    name,
                    username: Some(trimmed),
                });
            }
            VaultAsk::RotateUsername { name } if !trimmed.is_empty() => {
                self.ask_vault(VaultAsk::RotateSecret {
                    name,
                    username: Some(trimmed),
                });
            }
            ask => self.answer_vault(ask, value, trimmed),
        }
    }

    /// The last answer to a question: the action it makes, if any.
    fn answer_vault(&mut self, ask: VaultAsk, value: String, trimmed: String) {
        let yes = trimmed.eq_ignore_ascii_case("y");
        let action = match ask {
            VaultAsk::AddSecret {
                kind,
                name,
                username,
            } if !value.is_empty() => VaultAction::Add {
                name,
                kind,
                username,
                secret: value,
            },
            VaultAsk::RotateSecret { name, username } if !value.is_empty() => VaultAction::Rotate {
                name,
                username,
                secret: value,
            },
            VaultAsk::Integrations { name } => VaultAction::SetIntegrations {
                name,
                integrations: split_list(&trimmed),
            },
            VaultAsk::HostBound { name } => match host_bound(&trimmed) {
                Some(cloud) => VaultAction::SetCloud { name, cloud },
                None => return self.ask_vault_host_bound(name),
            },
            VaultAsk::Copy { name } if !trimmed.is_empty() => VaultAction::Reveal {
                name,
                typed: trimmed,
            },
            VaultAsk::ConfirmDelete { name } if yes => VaultAction::Delete { name },
            VaultAsk::ConfirmRekey if yes => VaultAction::Rekey,
            _ => return,
        };
        self.act_on_vault(action);
    }
}

/// `a, b,c` as `[a, b, c]`, blanks left out.
fn split_list(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

/// `ENV host,host` as host-bound delivery; `None` without a host.
fn host_bound(text: &str) -> Option<VaultCloud> {
    let (env, hosts) = text.split_once(char::is_whitespace)?;
    let hosts = split_list(hosts);
    (!hosts.is_empty()).then(|| VaultCloud::HostBound {
        env: env.trim().to_string(),
        hosts,
    })
}
