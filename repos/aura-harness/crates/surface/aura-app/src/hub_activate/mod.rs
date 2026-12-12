//! `aura cloud activate` (`docs/aura-in-the-cloud.md` P6a-3): what the
//! device brings to [`aura_engine_cloud::hub_host::activate`]. That is
//! its own boxd client, this install's id, the cloud build it adopted,
//! where the hub's key comes from, and aura-api's hub routes with the
//! user's zID sign-in ([`DeviceGrants`]).
//!
//! ## Invariants
//!
//! - The admin key that mints the hub's key, when one is given, is used
//!   only by the minting client here. It is never sent to the hub's
//!   machine and never logged ([`aura_config::BoxdApiKey`] redacts
//!   itself).
//! - The hub's build is one the cloud made, held by the build provider or
//!   the runner's cache, named by the sidecar adoption wrote. Without
//!   one, nothing is made and the user is told how to get one.
//! - The hub holds no zID session and no `DATABASE_URL`: it gets its
//!   own boxd key and a grant for its own key (`docs/cloud-isolation.md`
//!   D3, D4, I3).

mod confirm;
mod device;
mod grants;
#[cfg(test)]
mod tests;

use std::path::Path;

use aura_config::{BoxdApiKey, BoxdCredential, CloudConfig, MachineSize};
use aura_engine_cloud::build_cache::{sidecar_path, CachedBuild};
use aura_engine_cloud::hub_host::activate::{
    activate, Activation, HubActivation, HubGrants, HubKey,
};
use aura_engine_cloud::provider::MachineOrigin;
use aura_engine_cloud::snapshots::cloud_binary_path;
use aura_engine_cloud::CloudError;

pub use aura_engine_cloud::hub_host::activate::{
    Activated, ActivationError, ActivationStep, ConfirmExposure, Exposure, KeyHandedOver,
};
pub use confirm::{confirms, TerminalConfirm, DECLINED, NO_TERMINAL};
pub use device::DeviceBoxd;
pub use grants::{parse_hub_key, DeviceGrants, HubAccount, HubRow};

/// The hub machine's size (C5).
pub const HUB_SIZE: MachineSize = MachineSize::S2x8;

/// Where the hub's own boxd key comes from.
#[derive(Debug, Clone, Default)]
pub enum KeySource {
    /// Minted with this computer's own boxd key.
    #[default]
    Device,
    /// Minted with an org admin's key, used here only.
    Admin(BoxdApiKey),
    /// Minted by hand, because boxd lets no API key mint.
    HandMinted(BoxdApiKey),
}

/// Why `aura cloud activate` didn't run or stopped.
#[derive(Debug, thiserror::Error)]
pub enum ActivateError {
    /// No boxd key on this computer.
    #[error("{}", aura_config::MISSING_CREDENTIAL_NOTICE)]
    NoBoxdKey,
    /// This computer's hub never used the cloud, so it has no install id.
    #[error(
        "this computer's hub has no cloud install yet ({0} is missing): start Aura with cloud \
         on (`aura cloud setup`, then an agent on a machine of its own) and run this again"
    )]
    NoInstall(String),
    /// No cloud build was adopted here.
    #[error(
        "no cloud build to put on the hub ({path}: {why}). Move an agent to the cloud first, \
         so Aura adopts the build provider's build, then run this again. A build from this \
         computer is never uploaded"
    )]
    NoBuild {
        /// The sidecar looked for.
        path: String,
        /// Why it doesn't do.
        why: String,
    },
    /// A boxd client couldn't be made.
    #[error("boxd: {0}")]
    Boxd(#[from] CloudError),
    /// aura-api's client couldn't be made.
    #[error("aura-api: {0}")]
    Api(#[from] aura_hub_client::HubApiError),
    /// A step stopped.
    #[error("activation stopped: {0}")]
    Step(#[from] ActivationError),
    /// aura-api couldn't say whether the user has a cloud hub.
    #[error("aura-api couldn't say whether you have a cloud hub: {0}")]
    Account(String),
}

/// This install's id, from the placements file in `cloud_home`.
#[must_use]
pub fn saved_install(cloud_home: &Path) -> Option<String> {
    std::fs::read_to_string(cloud_home.join("placements.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|file| file.get("install")?.as_str().map(str::to_string))
        .filter(|install| !install.is_empty())
}

/// The cloud build this computer adopted, as its sidecar in `cloud_home`
/// names it.
///
/// # Errors
/// [`ActivateError::NoBuild`] when there is none or it doesn't read.
pub fn adopted_build(cloud_home: &Path) -> Result<CachedBuild, ActivateError> {
    let path = sidecar_path(&cloud_binary_path(cloud_home));
    let no_build = |why: String| ActivateError::NoBuild {
        path: path.display().to_string(),
        why,
    };
    let bytes = std::fs::read(&path).map_err(|err| no_build(err.to_string()))?;
    serde_json::from_slice(&bytes).map_err(|err| no_build(format!("doesn't read: {err}")))
}

/// The hub machine of `install`.
#[must_use]
pub fn hub_plan(install: &str) -> HubActivation {
    HubActivation {
        install_id: install.to_string(),
        machine: format!("aura-hub-{install}"),
        origin: MachineOrigin::Fresh,
        size: HUB_SIZE,
    }
}

/// What a run needs from this computer: the hub machine of its install
/// and the cloud build it adopted.
#[derive(Debug, Clone)]
pub struct Prepared {
    /// The hub machine to find or make.
    pub plan: HubActivation,
    /// The build it gets.
    pub build: CachedBuild,
}

/// This install's hub plan and adopted build, from the cloud folder
/// `cloud_home`.
///
/// # Errors
/// [`ActivateError::NoInstall`] or [`ActivateError::NoBuild`].
pub fn prepare(cloud_home: &Path) -> Result<Prepared, ActivateError> {
    let placements = cloud_home.join("placements.json");
    let install = saved_install(cloud_home)
        .ok_or_else(|| ActivateError::NoInstall(placements.display().to_string()))?;
    Ok(Prepared {
        plan: hub_plan(&install),
        build: adopted_build(cloud_home)?,
    })
}

/// Who a run asks and tells: `confirm` about what the review names,
/// `on_step` as each step starts.
pub struct Asking<'a> {
    /// Asked to confirm what the review names.
    pub confirm: &'a dyn ConfirmExposure,
    /// Told each step as it starts.
    pub on_step: &'a (dyn Fn(ActivationStep) + Send + Sync),
}

/// Run the activation of `prepared` with the device's boxd `device`, the
/// hub's key from `key`, and aura-api's hub routes `grants`.
///
/// # Errors
/// [`ActivateError::Step`] naming the step that stopped.
pub async fn run_on(
    device: &DeviceBoxd,
    prepared: Prepared,
    key: HubKey<'_>,
    grants: &dyn HubGrants,
    asking: Asking<'_>,
) -> Result<Activated, ActivateError> {
    let run = Activation {
        device: device.vms.as_ref(),
        roster: device.roster.as_ref(),
        confirm: asking.confirm,
        plan: prepared.plan,
        build: prepared.build,
        key,
        reach: device.reach.as_ref(),
        grants,
        on_step: asking.on_step,
    };
    Ok(activate(run).await?)
}

/// Run the activation with this computer's cloud settings `config`, the
/// user's fresh zID token `zid` and the cloud folder `cloud_home`,
/// asking `confirm` about who else in the org reaches the user's machines
/// (before anything is made) and telling `on_step` each step.
///
/// # Errors
/// [`ActivateError`] naming what was missing or which step stopped.
pub async fn activate_with(
    config: &CloudConfig,
    zid: &str,
    cloud_home: &Path,
    key: KeySource,
    confirm: &dyn ConfirmExposure,
    on_step: &(dyn Fn(ActivationStep) + Send + Sync),
) -> Result<Activated, ActivateError> {
    if !config.is_configured() {
        return Err(ActivateError::NoBoxdKey);
    }
    let prepared = prepare(cloud_home)?;
    let device = DeviceBoxd::from_config(config)?;
    let admin = match &key {
        KeySource::Admin(admin) => Some(DeviceBoxd::from_config(&with_key(config, admin))?),
        KeySource::Device | KeySource::HandMinted(_) => None,
    };
    let minter = admin.as_ref().unwrap_or(&device);
    let hub_key = match key {
        KeySource::HandMinted(given) => HubKey::Given(given),
        KeySource::Device | KeySource::Admin(_) => HubKey::Mint {
            keys: minter.keys.as_ref(),
            org: device.org.clone(),
        },
    };
    let grants = DeviceGrants::new(&aura_config::aura_api_env::aura_api_origin(), zid)?;
    let asking = Asking { confirm, on_step };
    run_on(&device, prepared, hub_key, &grants, asking).await
}

/// `config` acting with `key` instead of its own credential.
fn with_key(config: &CloudConfig, key: &BoxdApiKey) -> CloudConfig {
    CloudConfig {
        credential: Some(BoxdCredential::ApiKey(key.clone())),
        ..config.clone()
    }
}

/// What to tell the user once the activation ran.
#[must_use]
pub fn describe(done: &Activated) -> String {
    let mut lines = vec![format!(
        "Your cloud hub runs on {} ({}), hub {} of zID user {}.",
        done.machine,
        if done.created {
            "made now"
        } else {
            "already there"
        },
        done.hub_id,
        done.user
    )];
    lines.push(if done.build_installed {
        "It got the cloud build from the build provider.".to_string()
    } else {
        "It already had the cloud build.".to_string()
    });
    lines.push(match &done.key {
        KeyHandedOver::Minted { name, replaced, .. } => format!(
            "It holds its own org-kind boxd key {name} (90 days){}.",
            match replaced {
                0 => String::new(),
                n => format!("; {n} earlier one(s) deleted"),
            }
        ),
        KeyHandedOver::Given => "It holds the org-kind boxd key you minted for it.".to_string(),
    });
    lines.extend(
        done.warnings
            .iter()
            .map(|warning| format!("Note: {warning}")),
    );
    lines.push("Run `aura cloud activate` again to finish a stopped run or rotate its key.".into());
    lines.join("\n")
}
