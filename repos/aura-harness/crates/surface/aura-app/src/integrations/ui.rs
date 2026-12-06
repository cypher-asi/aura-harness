//! The Integrations panel's side in the app: each action runs off the
//! event loop, then the list goes back (`UiCommand::SetIntegrations`) at
//! once with what the action said, and again as each integration's
//! check comes back ([`super::panel`]).

use super::{write, Integrations};
use aura_engine_integrations::{AuthKind, Check, FieldKind, Manifest, Registry, Secret, Status};
use aura_ui::events::{
    IntegrationAction, IntegrationFieldKind, IntegrationFieldView, IntegrationNote,
    IntegrationState, IntegrationView, LoginLabels,
};
use aura_ui::UiCommand;
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing::info;

/// What a row says while its first check runs.
const CHECKING: &str = "checking…";

/// Run `action` on integration `id` and send the list back
/// ([`answer`]). Does nothing before the integrations are opened.
pub(crate) fn act(commands: mpsc::Sender<UiCommand>, id: String, action: IntegrationAction) {
    let Some(service) = super::get().map(Arc::clone) else {
        return;
    };
    tokio::spawn(answer(service, commands, id, action));
}

/// Run `action` on `id`, then send the list at once, from what is known,
/// and again as each integration's check comes back. What is slow
/// (the checks, the commit-credit lookup) holds up no list.
pub(crate) async fn answer(
    service: Arc<Integrations>,
    commands: mpsc::Sender<UiCommand>,
    id: String,
    action: IntegrationAction,
) {
    if let Some(said) = service.run(&id, action).await {
        service.note(id, said);
    }
    service.send_panel(&commands).await;
    service.refresh_sending(Some(&commands)).await;
}

impl Integrations {
    /// Run `action` on `id`: what it said, and whether it worked; `None`
    /// for a refresh.
    pub(crate) async fn run(&self, id: &str, action: IntegrationAction) -> Option<(bool, String)> {
        let registry = &self.registry;
        let said = match action {
            IntegrationAction::Refresh => return None,
            IntegrationAction::Connect { secret } => registry
                .connect(id, Secret::new(secret))
                .await
                .map(|report| format!("connected: {}", report.summary)),
            IntegrationAction::ConnectLogin { username, password } => registry
                .connect_login(id, &username, &password)
                .await
                .map(|report| format!("connected: {}", report.summary)),
            IntegrationAction::Test => registry.test(id).await.map(|report| report.summary),
            IntegrationAction::Disconnect => registry.disconnect(id).await.map(|removed| {
                if removed {
                    "the stored key was removed".to_string()
                } else {
                    "no stored key to remove".to_string()
                }
            }),
            IntegrationAction::Configure { key, value } => registry
                .configure(id, &key, &value)
                .await
                .map(|()| format!("{key} saved")),
            IntegrationAction::Save { changes } => self.save(id, changes).await,
        };
        info!(integration = %id, ok = said.is_ok(), "Integration action done");
        Some(match said {
            Ok(text) => (true, text),
            Err(error) => (false, error.to_string()),
        })
    }

    /// Keep what an action on `id` said, and whether it worked, as its
    /// last note, numbered after every note kept so far.
    pub(crate) fn note(&self, id: String, (ok, text): (bool, String)) {
        let mut notes = write(&self.notes);
        let seq = notes.values().map(|note| note.seq).max().unwrap_or(0) + 1;
        notes.insert(id, IntegrationNote { text, ok, seq });
    }
}

/// `manifest`'s integration as the panel shows it: its last `check`,
/// `Checking` before it has one, and its last action's `note` on it; a
/// failed last action shows the row failed.
pub(super) fn view(
    registry: &Registry,
    manifest: &Manifest,
    check: Option<&Check>,
    note: Option<IntegrationNote>,
) -> IntegrationView {
    let (state, status) = state_of(check, note.as_ref());
    let login = match &manifest.auth {
        AuthKind::CliLogin { login, .. } => Some(login.clone()),
        _ => None,
    };
    IntegrationView {
        id: manifest.id.to_string(),
        name: manifest.name.clone(),
        icon: manifest.icon.clone(),
        description: manifest.description.clone(),
        provides: manifest.provides.clone(),
        state,
        status,
        takes_key: manifest.auth.key().map(|key| key.label.clone()),
        takes_login: manifest.auth.login().map(|login| LoginLabels {
            username: login.username_label.clone(),
            password: login.password_label.clone(),
        }),
        login,
        stored: check.is_some_and(|check| check.stored),
        // An advanced field (an API URL override) shows once it is set
        // to something other than its default.
        config: registry
            .config_values(manifest)
            .iter()
            .filter(|(field, value)| !field.advanced || *value != field.default)
            .map(|(field, value)| IntegrationFieldView {
                key: field.key.clone(),
                label: field.label.clone(),
                value: value.clone(),
                kind: field_kind(&field.kind),
            })
            .collect(),
        tools: manifest
            .tools
            .iter()
            .map(|tool| aura_engine_integrations::tool_name(&manifest.id, &tool.name))
            .collect(),
        access: registry.access(&manifest.id).describe(),
        note,
    }
}

/// What values a setting takes, as the view says it.
pub(super) fn field_kind(kind: &FieldKind) -> IntegrationFieldKind {
    match kind {
        FieldKind::Text => IntegrationFieldKind::Text,
        FieldKind::Url => IntegrationFieldKind::Url,
        FieldKind::Bool => IntegrationFieldKind::Bool,
        FieldKind::Choice(choices) => IntegrationFieldKind::Choice {
            choices: choices.clone(),
        },
        FieldKind::Number { min, max, integer } => IntegrationFieldKind::Number {
            min: *min,
            max: *max,
            integer: *integer,
        },
    }
}

/// The row's state and what it says: its `check`'s, `Checking` before
/// it has one, and failed when its last action (`note`) failed.
fn state_of(check: Option<&Check>, note: Option<&IntegrationNote>) -> (IntegrationState, String) {
    let (state, status) = match check.map(|check| &check.status) {
        Some(Status::Connected { via }) => (IntegrationState::Connected, via.clone()),
        Some(Status::NotConnected { hint }) => (IntegrationState::NotConnected, hint.clone()),
        Some(Status::Misconfigured { why }) => (IntegrationState::Failed, why.clone()),
        None => (IntegrationState::Checking, CHECKING.to_string()),
    };
    if note.is_some_and(|note| !note.ok) {
        return (IntegrationState::Failed, status);
    }
    (state, status)
}
