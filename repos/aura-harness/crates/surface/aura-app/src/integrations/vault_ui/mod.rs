//! The VAULT screen's actions (`docs/render-network-and-vault.md`, phase
//! V4): each runs on the vault as the user, then the screen is sent back
//! with what it said as its note.
//!
//! - **Add and Rotate** of an integration's entry (`integration.<id>`)
//!   go through the registry's Connect, so its health check passes
//!   before the value is stored. Other entries are written directly.
//! - **Reveal** builds the [`RevealGrant`] from the name the user typed;
//!   the vault checks it and audits `reveal` (or `deny`). The value goes
//!   out only as [`UiCommand::CopySecret`], which the screen puts on the
//!   clipboard without drawing it.
//! - **No note names a value**: errors are [`VaultError`]s, which never
//!   carry one.
//!
//! Every vault call is blocking IO, so it runs in `spawn_blocking`.

mod view;

#[cfg(test)]
mod tests;

use super::{read, Integrations};
use aura_engine_integrations::Secret;
use aura_store_vault::{
    AuditFilter, EntryName, NewMeta, Policy, Principal, RevealGrant, SecretValue, Vault, VaultError,
};
use aura_ui::events::{
    IntegrationNote, RevealedSecret, VaultAction, VaultAuditView, VaultKind, VaultView,
};
use aura_ui::UiCommand;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing::info;

/// The most audit rows the screen shows at once.
const AUDIT_ROWS: usize = 500;

/// What one action brought back besides its note.
#[derive(Debug, Default)]
pub(crate) struct Outcome {
    /// What it said, and whether it worked
    said: Option<(bool, String)>,
    /// The audit asked for
    audit: Option<VaultAuditView>,
    /// A value to copy: the entry's name and its value
    copy: Option<(String, RevealedSecret)>,
}

impl Outcome {
    fn said(result: Result<String, String>) -> Self {
        Self {
            said: Some(match result {
                Ok(text) => (true, text),
                Err(text) => (false, text),
            }),
            ..Self::default()
        }
    }
}

/// Run `action` and send the screen back (and, for a reveal, the value
/// to copy first). Does nothing before the integrations are opened.
pub(crate) fn act(commands: mpsc::Sender<UiCommand>, action: VaultAction) {
    let Some(service) = super::get().map(Arc::clone) else {
        return;
    };
    tokio::spawn(async move {
        let changes = !matches!(action, VaultAction::Refresh | VaultAction::Audit { .. });
        let outcome = service.run_vault(action).await;
        if changes {
            service.refresh().await;
        }
        let screen = service.vault_screen(outcome.said, outcome.audit).await;
        // A closed UI takes no more commands; nothing to do then.
        if let Some((name, value)) = outcome.copy {
            let _ = commands.send(UiCommand::CopySecret { name, value }).await;
        }
        let _ = commands.send(UiCommand::SetVault(Box::new(screen))).await;
    });
}

impl Integrations {
    /// The vault the VAULT screen shows.
    #[must_use]
    pub fn vault(&self) -> &Arc<Vault> {
        &self.vault
    }

    /// Run `action` on the vault as the user.
    pub(crate) async fn run_vault(&self, action: VaultAction) -> Outcome {
        match action {
            VaultAction::Refresh => Outcome::default(),
            VaultAction::Add {
                name,
                kind,
                username,
                secret,
            } => self.store_value(name, kind, username, secret, false).await,
            VaultAction::Rotate {
                name,
                username,
                secret,
            } => {
                let kind = self.kind_of(&name).await;
                self.store_value(name, kind, username, secret, true).await
            }
            VaultAction::Audit { name } => self.audit(name).await,
            VaultAction::Reveal { name, typed } => self.reveal(name, typed).await,
            other => Outcome::said(self.change(other).await),
        }
    }

    /// The screen as it stands, with `said` as a new note.
    pub(crate) async fn vault_screen(
        &self,
        said: Option<(bool, String)>,
        audit: Option<VaultAuditView>,
    ) -> VaultView {
        let vault = Arc::clone(&self.vault);
        let listed = tokio::task::spawn_blocking(move || vault.list())
            .await
            .map_err(|e| e.to_string())
            .and_then(|listed| listed.map_err(|e| e.to_string()));
        let (entries, failed) = match listed {
            Ok(entries) => (entries, None),
            Err(why) => (
                Vec::new(),
                Some((false, format!("the vault can't be read: {why}"))),
            ),
        };
        let note = failed.or(said).map(|(ok, text)| IntegrationNote {
            text,
            ok,
            seq: self.vault_notes.fetch_add(1, Ordering::Relaxed) + 1,
        });
        let failing = read(&self.cloud_hub)
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .map(|hub| hub.vault_delivery_failing())
            .unwrap_or_default();
        let mut entries = view::entries(&entries, aura_core_types::time::now_ms());
        view::mark_failing(&mut entries, &failing);
        VaultView {
            persistent: self.vault.is_persistent(),
            entries,
            audit,
            note,
        }
    }

    async fn kind_of(&self, name: &str) -> VaultKind {
        let Ok(name) = EntryName::new(name) else {
            return VaultKind::default();
        };
        let entry = self.blocking(move |vault| vault.entry(&name)).await;
        entry
            .ok()
            .flatten()
            .map_or(VaultKind::default(), |meta| view::kind(meta.kind))
    }

    /// Add or rotate `name`. An integration's entry is connected through
    /// the registry instead, which checks it first.
    async fn store_value(
        &self,
        name: String,
        kind: VaultKind,
        username: Option<String>,
        secret: String,
        rotate: bool,
    ) -> Outcome {
        let entry = match EntryName::new(name) {
            Ok(entry) => entry,
            Err(why) => return Outcome::said(Err(why.to_string())),
        };
        if let Some(id) = self.registered_owner(&entry) {
            if kind == VaultKind::Login {
                return Outcome::said(Err(format!(
                    "{id} signs in with a key, not a username and password"
                )));
            }
            let connected = self.registry.connect(&id, Secret::new(secret)).await;
            info!(entry = %entry, ok = connected.is_ok(), "vault entry stored through Connect");
            return Outcome::said(
                connected
                    .map(|report| format!("`{entry}` checked and stored: {}", report.summary))
                    .map_err(|e| e.to_string()),
            );
        }
        let value = value_of(kind, username, secret);
        let done = self
            .blocking(move |vault| {
                let stored = if rotate {
                    vault.rotate(&entry, &value, &Principal::User)
                } else {
                    vault.put(&entry, &value, NewMeta::default(), &Principal::User)
                };
                stored.map(|meta| {
                    let verb = if rotate { "rotated" } else { "added" };
                    format!("`{entry}` {verb} (v{})", meta.version)
                })
            })
            .await;
        Outcome::said(done.map_err(|e| e.to_string()))
    }

    /// The integration a name like `integration.<id>` belongs to, when it
    /// is registered here.
    fn registered_owner(&self, entry: &EntryName) -> Option<String> {
        let id = entry.owner_integration()?;
        self.registry.get(id).map(|_| id.to_string())
    }

    async fn audit(&self, name: Option<String>) -> Outcome {
        let filter_name = match name.as_deref().map(EntryName::new).transpose() {
            Ok(filter_name) => filter_name,
            Err(why) => return Outcome::said(Err(why.to_string())),
        };
        let filter = AuditFilter {
            name: filter_name,
            limit: Some(AUDIT_ROWS),
        };
        match self.blocking(move |vault| vault.audit(&filter)).await {
            Ok(events) => Outcome {
                audit: Some(VaultAuditView {
                    name,
                    rows: events.iter().map(view::audit_row).collect(),
                }),
                ..Outcome::default()
            },
            Err(why) => Outcome::said(Err(why.to_string())),
        }
    }

    async fn reveal(&self, name: String, typed: String) -> Outcome {
        let entry = match EntryName::new(name.clone()) {
            Ok(entry) => entry,
            Err(why) => return Outcome::said(Err(why.to_string())),
        };
        let grant = RevealGrant::typed(typed);
        let revealed = self
            .blocking(move |vault| vault.reveal(&entry, &grant))
            .await;
        match revealed {
            Ok(value) => Outcome {
                said: Some((true, format!("`{name}`'s value is on the clipboard"))),
                copy: Some((name, RevealedSecret::new(value.expose()))),
                ..Outcome::default()
            },
            Err(why) => Outcome::said(Err(why.to_string())),
        }
    }

    /// Run a change of an entry's metadata, a delete or a rekey.
    async fn change(&self, action: VaultAction) -> Result<String, String> {
        let done = self
            .blocking(move |vault| change_blocking(vault, action))
            .await;
        done.map_err(|e| e.to_string())
    }

    async fn blocking<T, F>(&self, work: F) -> Result<T, VaultError>
    where
        T: Send + 'static,
        F: FnOnce(&Vault) -> Result<T, VaultError> + Send + 'static,
    {
        let vault = Arc::clone(&self.vault);
        tokio::task::spawn_blocking(move || work(&vault))
            .await
            .unwrap_or_else(|join| {
                Err(VaultError::Store {
                    context: "running on the blocking pool".to_string(),
                    detail: join.to_string(),
                })
            })
    }
}

/// A value of `kind` from what the user typed.
fn value_of(kind: VaultKind, username: Option<String>, secret: String) -> SecretValue {
    match kind {
        VaultKind::ApiKey => SecretValue::api_key(secret),
        VaultKind::Token => SecretValue::token(secret, None),
        VaultKind::Login => SecretValue::login(username.unwrap_or_default(), secret),
        VaultKind::Generic => SecretValue::generic(secret),
    }
}

/// [`Integrations::change`]'s work, on the blocking pool.
fn change_blocking(vault: &Vault, action: VaultAction) -> Result<String, VaultError> {
    match action {
        VaultAction::SetIntegrations { name, integrations } => {
            update_policy(vault, &name, |policy| policy.integrations = integrations)
                .map(|()| format!("`{name}`'s integrations saved"))
        }
        VaultAction::SetAccess { name, access } => {
            let said = format!("`{name}` may be used for {}", access.describe());
            update_policy(vault, &name, |policy| policy.access = access).map(|()| said)
        }
        VaultAction::SetCloud { name, cloud } => {
            let said = format!("`{name}`: {}", cloud.describe());
            update_meta(vault, &name, |meta| {
                meta.cloud = view::cloud_delivery(cloud);
            })
            .map(|()| said)
        }
        VaultAction::Delete { name } => {
            let entry = EntryName::new(name.clone())?;
            Ok(if vault.delete(&entry, &Principal::User)? {
                format!("`{name}` deleted")
            } else {
                format!("the vault holds no `{name}`")
            })
        }
        VaultAction::Rekey => vault.rekey(&Principal::User).map(|stats| {
            format!(
                "vault key replaced (v{}): {} values sealed again; older copies can't be opened",
                stats.key_version, stats.entries
            )
        }),
        // The rest are run by `run_vault` itself.
        _ => Ok(String::new()),
    }
}

fn update_policy(
    vault: &Vault,
    name: &str,
    change: impl FnOnce(&mut Policy),
) -> Result<(), VaultError> {
    update_meta(vault, name, |meta| {
        let mut policy = meta.policy.take().unwrap_or_default();
        change(&mut policy);
        meta.policy = Some(policy);
    })
}

/// Change `name`'s metadata, keeping what `change` leaves alone.
fn update_meta(
    vault: &Vault,
    name: &str,
    change: impl FnOnce(&mut NewMeta),
) -> Result<(), VaultError> {
    let entry = EntryName::new(name)?;
    let Some(current) = vault.entry(&entry)? else {
        return Err(VaultError::NotFound { name: entry });
    };
    let mut meta = NewMeta {
        label: current.label,
        policy: Some(current.policy),
        cloud: current.cloud,
        expires_at_ms: current.expires_at_ms,
    };
    change(&mut meta);
    vault.update(&entry, meta, &Principal::User).map(drop)
}
