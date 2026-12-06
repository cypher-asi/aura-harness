//! This process's integrations: the [`Registry`] of every integration
//! (GitHub, boxd, and any added since), opened once at startup.
//!
//! - Credentials entered in the Integrations panel are kept in the
//!   local store's vault (`aura-store-vault`), each as
//!   `integration.<id>`; `secrets.sealed` is moved in on the first start
//!   with one. Without a sealed store they are sealed in that file, and
//!   without even a key kept in memory for the session; never in plain
//!   text ([`secrets`]).
//! - Settings go in `<data_dir>/integrations/config.json`, and Render
//!   Network's spend ledger in `render-network-ledger.json` beside it.
//!   Render Network's transfers run on one table kept here, which tells
//!   the agent when one ends ([`Integrations::set_transfer_notices`]).
//! - Kernels are built synchronously, so which integrations are
//!   connected is kept as a snapshot ([`Integrations::refresh`], at
//!   startup and after every change), and their tools are registered on
//!   each agent's executor from it. Every call checks connection and
//!   access again.
//! - The panel's list goes out at once from what is known, and again as
//!   each integration's check, run in parallel, comes back; the checks
//!   are kept between openings ([`panel`]).
//! - The GitHub token stored here is also kept for the REPO tab, which
//!   reads it after `GH_TOKEN` and `GITHUB_TOKEN`.

use aura_agent_kernel::ToolModeClass;
use aura_engine_integrations::builtin::{builtin, BuiltinOptions};
use aura_engine_integrations::{
    tool_name, IntegrationId, Registry, Secret, SecretStore, SECRETS_FILE, SETTINGS_FILE,
};
use aura_exec_tools::render_network::transfer::Transfers;
use aura_exec_tools::{Tool, ToolExecutor};
use aura_model::ToolDefinition;
use aura_store_db::RocksStore;
use aura_store_vault::{SystemClock, Vault};
use aura_ui::UiCommand;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::{Arc, OnceLock, RwLock};
use tokio::sync::mpsc;
use tracing::{info, warn};

pub mod cloud;
mod cloud_tools;
mod credit;
mod panel;
mod save;
mod secrets;
mod transfers;
mod ui;
mod vault_cloud;
mod vault_ui;
pub(crate) use ui::act;
pub(crate) use vault_ui::act as act_on_vault;

/// The folder in the data directory integrations keep their files in.
pub const DIR: &str = "integrations";

/// The process's integrations, once opened.
static SERVICE: OnceLock<Arc<Integrations>> = OnceLock::new();

/// Every integration of this process and what is known about them now.
pub struct Integrations {
    registry: Arc<Registry>,
    /// Ids connected at the last [`Self::refresh`]
    connected: RwLock<HashSet<IntegrationId>>,
    /// Each integration's last check, for the panel ([`panel`])
    checks: panel::CheckCache,
    /// GitHub's stored token, for the REPO tab
    github_token: RwLock<Option<Secret>>,
    /// What each integration's last action said, for the panel
    notes: RwLock<std::collections::HashMap<String, aura_ui::events::IntegrationNote>>,
    /// Whether boxd had a stored key at the last refresh, for the cloud
    /// views ([`cloud::cloud_configured`])
    boxd_stored: std::sync::atomic::AtomicBool,
    /// The user's GitHub account and credit choice ([`credit`])
    credit: RwLock<credit::CreditState>,
    /// The cloud hub credit is handed to, once attached
    cloud_hub: RwLock<Option<std::sync::Weak<aura_engine_cloud::hub::CloudHub>>>,
    /// The vault the VAULT screen shows: the sealed store's, else one in
    /// memory for the session ([`vault_ui`])
    vault: Arc<Vault>,
    /// How many vault actions have finished, numbering their notes
    vault_notes: std::sync::atomic::AtomicU64,
    /// Render Network's transfers
    render_transfers: Arc<Transfers>,
}

/// Open this process's integrations under `data_dir`, once; later calls
/// return the first. Starts a [`Integrations::refresh`] when a runtime
/// is running.
pub fn open(data_dir: &Path, store: Option<&RocksStore>) -> Arc<Integrations> {
    let service = SERVICE.get_or_init(|| Arc::new(Integrations::new(data_dir, store)));
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        let service = Arc::clone(service);
        runtime.spawn(async move { service.refresh().await });
    }
    Arc::clone(service)
}

/// The process's integrations, if [`open`] ran.
pub fn get() -> Option<&'static Arc<Integrations>> {
    SERVICE.get()
}

/// [`Integrations::tool_classes`] of the process's integrations; empty
/// when [`open`] didn't run.
#[must_use]
pub fn tool_classes() -> BTreeMap<String, ToolModeClass> {
    get().map(|i| i.tool_classes()).unwrap_or_default()
}

/// `tools` with the integration tools agent `agent` may use now
/// appended ([`Integrations::tool_definitions`]), skipping names already
/// there.
#[must_use]
pub fn with_tools_for(mut tools: Vec<ToolDefinition>, agent: &str) -> Vec<ToolDefinition> {
    let Some(integrations) = get() else {
        return tools;
    };
    for definition in integrations.tool_definitions(agent, None) {
        if !tools.iter().any(|tool| tool.name == definition.name) {
            tools.push(definition);
        }
    }
    tools
}

impl Integrations {
    /// The built-in integrations under `data_dir`, their credentials in
    /// `store`'s vault when it has one (blocking IO; see [`secrets`]).
    pub fn new(data_dir: &Path, store: Option<&RocksStore>) -> Self {
        let path = data_dir.join(DIR).join(SECRETS_FILE);
        let stores = secrets::secret_store(data_dir, &path, store);
        let service = Self::with_secrets(data_dir, stores.secrets);
        match stores.vault {
            Some(vault) => service.with_vault(vault),
            None => service,
        }
    }

    /// The built-in integrations under `data_dir` for a reader outside the
    /// session, which only reads credentials (blocking IO).
    pub fn read_only(data_dir: &Path) -> Self {
        let path = data_dir.join(DIR).join(SECRETS_FILE);
        Self::with_secrets(data_dir, secrets::read_only_store(data_dir, &path))
    }

    fn with_secrets(data_dir: &Path, secrets: Arc<dyn SecretStore>) -> Self {
        let dir = data_dir.join(DIR);
        let registry =
            match Registry::new(Arc::clone(&secrets)).with_settings_file(dir.join(SETTINGS_FILE)) {
                Ok(registry) => registry,
                Err(why) => {
                    warn!(%why, "Could not read the integrations' settings; starting without them");
                    Registry::new(secrets)
                }
            };
        let github_app =
            aura_config::CloudConfig::from_env().is_ok_and(|config| config.github_app.is_some());
        let options = BuiltinOptions {
            github_app,
            dir: Some(dir),
            render_transfers: None,
        };
        Self::with_registry(registry, options)
    }

    /// The built-ins added to `registry`.
    pub fn with_registry(mut registry: Registry, mut options: BuiltinOptions) -> Self {
        let render_transfers = options
            .render_transfers
            .get_or_insert_with(|| Arc::new(Transfers::new(reqwest::Client::new())))
            .clone();
        for integration in builtin(options) {
            if let Err(why) = registry.add(integration) {
                warn!(%why, "A built-in integration was not added");
            }
        }
        Self {
            registry: Arc::new(registry),
            connected: RwLock::default(),
            checks: panel::CheckCache::default(),
            github_token: RwLock::default(),
            notes: RwLock::default(),
            boxd_stored: std::sync::atomic::AtomicBool::new(false),
            credit: RwLock::default(),
            cloud_hub: RwLock::default(),
            vault: Arc::new(Vault::in_memory(Arc::new(SystemClock))),
            vault_notes: std::sync::atomic::AtomicU64::new(0),
            render_transfers,
        }
    }

    /// Tell agents through `notices` when their Render Network transfers
    /// end, from now on: a chat line and a prompt.
    pub(crate) fn set_transfer_notices(&self, notices: crate::event_loop::notices::NoticeSender) {
        self.render_transfers
            .set_notifier(Arc::new(transfers::TransferNotices(notices)));
    }

    /// The same, the VAULT screen showing `vault`: the one the
    /// credentials are kept in, when the store is sealed.
    #[must_use]
    pub fn with_vault(mut self, vault: Arc<Vault>) -> Self {
        self.vault = vault;
        self
    }

    /// The registry.
    #[must_use]
    pub fn registry(&self) -> &Arc<Registry> {
        &self.registry
    }

    /// Ask every integration whether it is connected, and keep the
    /// answer for kernels and the REPO tab.
    pub async fn refresh(&self) {
        self.refresh_sending(None).await;
    }

    /// [`Self::refresh`], sending the panel's list to `commands` as each
    /// integration's check comes back. The checks run first and at once;
    /// the commit-credit lookup, a network call, runs last, so the list
    /// never waits on it.
    pub(crate) async fn refresh_sending(&self, commands: Option<&mpsc::Sender<UiCommand>>) {
        self.check_all(commands).await;
        let connected: HashSet<IntegrationId> = self
            .registry
            .list()
            .into_iter()
            .filter(|manifest| {
                self.checks
                    .get(manifest.id.as_str())
                    .is_some_and(|check| check.status.is_connected())
            })
            .map(|manifest| manifest.id.clone())
            .collect();
        info!(connected = connected.len(), "Integrations checked");
        *write(&self.connected) = connected;
        let token = match self.registry.context("github").await {
            Ok(ctx) => ctx.secret().cloned(),
            Err(_) => None,
        };
        *write(&self.github_token) = token;
        let registry = Arc::clone(&self.registry);
        let boxd = tokio::task::spawn_blocking(move || registry.stored_secret("boxd"))
            .await
            .ok()
            .and_then(Result::ok)
            .flatten()
            .is_some();
        self.boxd_stored
            .store(boxd, std::sync::atomic::Ordering::Relaxed);
        self.refresh_credit().await;
    }

    /// Whether boxd had a stored key at the last [`Self::refresh`].
    #[must_use]
    pub fn has_stored_boxd_key(&self) -> bool {
        self.boxd_stored.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Register on `executor` the tools agent `agent` (hex id) may use,
    /// of every integration, connected or not: an executor lives as long
    /// as its kernel, and an integration connected later must be callable
    /// once its tools are offered ([`Self::tool_definitions`]). Every call
    /// checks connection and access again.
    pub fn register_tools(&self, executor: &mut ToolExecutor, agent: &str, channel: Option<&str>) {
        for tool in self.registry.tools_where((agent, channel), |_| true) {
            executor.register(Box::new(tool));
        }
    }

    /// The model-facing definitions of the tools agent `agent` (hex id)
    /// may use of the integrations connected at the last refresh: what a
    /// turn offers the model, so a newly connected integration shows up
    /// on the next turn.
    #[must_use]
    pub fn tool_definitions(&self, agent: &str, channel: Option<&str>) -> Vec<ToolDefinition> {
        let connected = read(&self.connected).clone();
        self.registry
            .tools_where((agent, channel), |id| connected.contains(id))
            .iter()
            .map(Tool::definition)
            .collect()
    }

    /// The mode class of every integration tool, for the kernel's mode
    /// gate and the approval prompts: `Read` tools are invocations, which
    /// plan and ask mode allow and the `ask` level runs without asking;
    /// the rest are network calls.
    #[must_use]
    pub fn tool_classes(&self) -> BTreeMap<String, ToolModeClass> {
        self.registry
            .list()
            .iter()
            .flat_map(|manifest| {
                manifest.tools.iter().map(|spec| {
                    let class = if spec.effect.is_read() {
                        ToolModeClass::Invoke
                    } else {
                        ToolModeClass::Network
                    };
                    (tool_name(&manifest.id, &spec.name), class)
                })
            })
            .collect()
    }

    /// The GitHub token the Integrations panel stored, if any.
    #[must_use]
    pub fn github_token(&self) -> Option<String> {
        read(&self.github_token)
            .as_ref()
            .map(|secret| secret.expose().to_string())
    }
}

fn read<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn write<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
