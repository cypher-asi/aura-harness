//! Ordinary account VMs and managed slots. The API authorizes each slot
//! against the current ZID and owns its spec and labels. A managed agent's
//! machine is launched through `/v1/cloud/launches` (`launch`).

mod bootstrap;
pub(crate) mod candidate;
pub(crate) mod model;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use aura_auth::AuthManager;
use aura_config::{aura_api_env::DEFAULT_AURA_API_URL, MachineSize};
use reqwest::{Client, StatusCode};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::error::{CloudError, CloudResult};
use crate::provider::{
    Balance, ExecOutput, HostSecret, MachineInfo, MachineLimit, MachineOrigin, MachineStatus,
    ManagedBootstrap, NewMachine, OrgUsage, SnapshotInfo, UsageReading, VmProvider,
    MACHINE_DISK_BYTES,
};
use crate::proxy_port::ProxyPort;
use crate::sizes::SizeOffer;

const TIMEOUT: Duration = Duration::from_secs(120);
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

pub(crate) struct ManagedProvider {
    auth: Arc<AuthManager>,
    client: Client,
    endpoint: String,
    // Only one active managed agent per account. Avoid resending unchanged
    // access on every turn. This fingerprint is never persisted or logged.
    published_plan: parking_lot::Mutex<Option<blake3::Hash>>,
    /// Whether the API answered [`aura_launch::wire::LAUNCH_PROTOCOL`];
    /// only that answer is kept (`launch::require_launches`).
    launches_served: std::sync::atomic::AtomicBool,
    /// Machines this provider launched through `/v1/cloud/launches`.
    launched: launch::LaunchedMachines,
    /// Test transport for launched nodes; never loaded from config.
    #[cfg(test)]
    pub(crate) node_base: Option<String>,
}

#[derive(Deserialize)]
struct Fleet {
    machines: Vec<Slot>,
}

#[derive(Deserialize)]
struct Slot {
    name: String,
    labels: BTreeMap<String, String>,
    domain: String,
    region: String,
    status: Status,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Running,
    Starting,
    Hibernated,
}

impl From<Slot> for MachineInfo {
    fn from(slot: Slot) -> Self {
        Self {
            id: slot.name.clone(),
            name: slot.name,
            labels: slot.labels,
            domain: slot.domain,
            region: slot.region,
            status: match slot.status {
                Status::Running => MachineStatus::Running,
                Status::Starting => MachineStatus::Creating,
                Status::Hibernated => MachineStatus::Hibernated,
            },
            isolated: true,
            shared: false,
            vcpu: MachineSize::S2x8.vcpu(),
            memory_bytes: MachineSize::S2x8.memory_bytes(),
            disk_bytes: MACHINE_DISK_BYTES,
            public_ip: String::new(),
            ssh_port: 0,
            source: None,
            created_ms: 0,
            boot_ms: 0,
            last_connected_ms: 0,
        }
    }
}

#[cfg(test)]
pub(crate) use tests::runner_fixture;

pub(crate) mod launch;
pub(crate) mod reconnect;

impl ManagedProvider {
    pub(crate) fn new(auth: Arc<AuthManager>) -> CloudResult<Self> {
        let endpoint = format!("{DEFAULT_AURA_API_URL}/v1/cloud/fleet");
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(TIMEOUT)
            .build()
            .map_err(|_| CloudError::Transport {
                endpoint: "managed fleet".into(),
                message: "could not build managed fleet client".into(),
            })?;
        Ok(Self {
            auth,
            client,
            endpoint,
            published_plan: parking_lot::Mutex::new(None),
            launches_served: std::sync::atomic::AtomicBool::new(false),
            launched: launch::LaunchedMachines::default(),
            #[cfg(test)]
            node_base: None,
        })
    }

    /// A provider of the API at `origin`, for tests that serve it in
    /// process.
    pub(crate) fn at(auth: Arc<AuthManager>, origin: &str) -> CloudResult<Self> {
        let mut provider = Self::new(auth)?;
        provider.endpoint = format!("{}/v1/cloud/fleet", origin.trim_end_matches('/'));
        Ok(provider)
    }

    async fn call(&self, action: &'static str, name: &str) -> CloudResult<Vec<Slot>> {
        let vm = action == "vm-list" || name.starts_with("aura-vm-");
        let action = if action == "vm-list" { "list" } else { action };
        if action != "list" && name.trim().is_empty() {
            return Err(CloudError::Rpc {
                op: action,
                code: "InvalidArgument".into(),
                message: "a managed slot name is required".into(),
            });
        }
        let fleet: Fleet = self
            .request_to(
                vm,
                action,
                &serde_json::json!({"action":action,"name":name}),
            )
            .await?;
        if fleet
            .machines
            .iter()
            .any(|slot| slot.name.trim().is_empty())
        {
            return Err(invalid(action));
        }
        Ok(fleet.machines)
    }

    async fn request<T: DeserializeOwned>(
        &self,
        action: &'static str,
        body: &(impl Serialize + Sync),
    ) -> CloudResult<T> {
        self.request_to(true, action, body).await
    }

    async fn request_to<T: DeserializeOwned>(
        &self,
        vm: bool,
        action: &'static str,
        body: &(impl Serialize + Sync),
    ) -> CloudResult<T> {
        let token = self.zid_token().await?;
        let endpoint = if vm {
            self.endpoint.replace("/v1/cloud/fleet", "/v1/cloud/vms")
        } else {
            self.endpoint.clone()
        };
        let response = self
            .client
            .post(endpoint)
            .bearer_auth(token.as_str())
            .json(body)
            .send()
            .await
            .map_err(|err| self.request_error(action, &err))?;
        self.decode(action, response, MAX_RESPONSE_BYTES).await
    }

    async fn zid_token(&self) -> CloudResult<zeroize::Zeroizing<String>> {
        self.auth
            .zid_access_token(330)
            .await
            .map_err(|_| CloudError::Auth("could not renew ZID session".into()))?
            .filter(|token| !token.trim().is_empty())
            .ok_or_else(|| CloudError::Auth(aura_config::ZID_REQUIRED_NOTICE.into()))
    }

    async fn decode<T: DeserializeOwned>(
        &self,
        action: &'static str,
        response: reqwest::Response,
        max_bytes: usize,
    ) -> CloudResult<T> {
        let status = response.status();
        if !status.is_success() {
            return Err(self
                .refusal(
                    action,
                    response,
                    CloudError::Rpc {
                        op: action,
                        code: if status == StatusCode::SERVICE_UNAVAILABLE {
                            "Unavailable".into()
                        } else {
                            status.as_u16().to_string()
                        },
                        message: format!("managed fleet request failed: HTTP {status}"),
                    },
                )
                .await);
        }
        self.read_json(action, response, max_bytes).await
    }

    // Only trust known status/code pairs. Response text is shown only as
    // the message of a launch failure (`model::explanation`).
    async fn refusal(
        &self,
        action: &'static str,
        response: reqwest::Response,
        other: CloudError,
    ) -> CloudError {
        match response.status() {
            StatusCode::FORBIDDEN if matches!(action, "model" | "wake" | "list") => {
                let body = self
                    .read_json::<serde_json::Value>("refusal", response, 4096)
                    .await
                    .ok();
                let code = body.as_ref().and_then(|v| v["error"]["code"].as_str());
                let explained = body.as_ref().and_then(model::explanation);
                model::refusal(action, code, explained)
            }
            StatusCode::FORBIDDEN => CloudError::FleetDenied(action),
            StatusCode::UNAUTHORIZED => {
                let body = self
                    .read_json::<serde_json::Value>("refusal", response, 4096)
                    .await
                    .ok();
                let code = body.as_ref().and_then(|v| v["error"]["code"].as_str());
                match code {
                    Some("FRESH_SIGN_IN_REQUIRED") => CloudError::FreshSignInRequired(action),
                    _ => CloudError::Auth(format!(
                        "managed fleet {action} rejected the session; sign in to ZID again"
                    )),
                }
            }
            _ => other,
        }
    }

    async fn read_json<T: DeserializeOwned>(
        &self,
        action: &'static str,
        mut response: reqwest::Response,
        max_bytes: usize,
    ) -> CloudResult<T> {
        let mut bytes = zeroize::Zeroizing::new(Vec::new());
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|err| self.request_error(action, &err))?
        {
            if chunk.len() > max_bytes - bytes.len() {
                return Err(invalid(action));
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| invalid(action))
    }

    fn request_error(&self, op: &'static str, err: &reqwest::Error) -> CloudError {
        if err.is_timeout() {
            CloudError::Timeout { op, after: TIMEOUT }
        } else if err.is_decode() {
            invalid(op)
        } else {
            CloudError::Transport {
                endpoint: "managed fleet".into(),
                message: format!("{op} failed; check your connection and fleet availability"),
            }
        }
    }

    async fn named(&self, action: &'static str, name: &str) -> CloudResult<Option<MachineInfo>> {
        let mut slots = self.call(action, name).await?;
        match slots.pop() {
            None => Ok(None),
            Some(slot) if slot.name == name && slots.is_empty() => Ok(Some(slot.into())),
            Some(_) => Err(invalid(action)),
        }
    }
}

fn invalid(op: &'static str) -> CloudError {
    CloudError::InvalidResponse {
        op,
        message: "invalid managed fleet response".into(),
    }
}

fn unsupported(op: &'static str) -> CloudError {
    CloudError::Rpc {
        op,
        code: "Unimplemented".into(),
        message: "operation unavailable for managed slots".into(),
    }
}

#[async_trait]
impl VmProvider for ManagedProvider {
    fn managed_bootstrap(&self) -> Option<&dyn ManagedBootstrap> {
        Some(self)
    }

    async fn create(&self, spec: &NewMachine, origin: &MachineOrigin) -> CloudResult<MachineInfo> {
        if *origin != MachineOrigin::Fresh {
            return Err(unsupported("create from snapshot or fork"));
        }
        if spec.shared || !spec.isolated || !spec.networks.is_empty() {
            return Err(unsupported("create shared or networked machine"));
        }
        self.named("ensure", &spec.name)
            .await?
            .ok_or_else(|| invalid("ensure"))
    }

    async fn get(&self, machine: &str) -> CloudResult<Option<MachineInfo>> {
        self.named("get", machine).await
    }

    async fn list(&self, label_selector: &[String]) -> CloudResult<Vec<MachineInfo>> {
        let runner = format!(
            "{}={}",
            crate::names::LABEL_ROLE,
            crate::queue_runner::ROLE_QUEUE_RUNNER
        );
        let action = if label_selector.contains(&runner) {
            "list"
        } else {
            "vm-list"
        };
        Ok(self
            .call(action, "")
            .await?
            .into_iter()
            .filter(|slot| {
                label_selector.iter().all(|selector| {
                    selector.split_once('=').is_some_and(|(key, value)| {
                        slot.labels.get(key).is_some_and(|actual| actual == value)
                    })
                })
            })
            .map(MachineInfo::from)
            .collect())
    }

    async fn destroy(&self, machine: &str) -> CloudResult<()> {
        if let Some(done) = self.destroy_launched(machine).await {
            return done;
        }
        self.named("destroy", machine).await.map(|_| ())
    }

    async fn wake(&self, machine: &str) -> CloudResult<()> {
        if let Some(done) = self.wake_launched(machine).await {
            return done;
        }
        self.named("wake", machine).await.map(|_| ())
    }

    async fn hibernate(&self, machine: &str) -> CloudResult<()> {
        if let Some(done) = self.sleep_launched(machine).await {
            return done;
        }
        self.named("hibernate", machine).await.map(|_| ())
    }

    async fn rename(&self, _: &str, _: &str) -> CloudResult<()> {
        Err(unsupported("rename"))
    }

    async fn set_labels(&self, _: &str, _: &BTreeMap<String, String>) -> CloudResult<()> {
        Err(unsupported("set_labels"))
    }

    async fn standby(&self, _: &str) -> CloudResult<()> {
        Err(unsupported("standby"))
    }

    async fn set_auto_hibernate(&self, _: &str, _: u32) -> CloudResult<()> {
        Err(unsupported("set_auto_hibernate"))
    }

    async fn set_auto_suspend(&self, _: &str, _: u32) -> CloudResult<()> {
        Err(unsupported("set_auto_suspend"))
    }

    async fn set_idle_ignore_outbound(&self, _: &str, _: bool) -> CloudResult<()> {
        Err(unsupported("set_idle_ignore_outbound"))
    }

    async fn set_bot_protection(&self, _: &str, _: bool) -> CloudResult<()> {
        Err(unsupported("set_bot_protection"))
    }

    async fn set_delete_after(&self, _: &str, _: u64) -> CloudResult<()> {
        Err(unsupported("set_delete_after"))
    }

    async fn pin_proxy_port(&self, _: &str, _: u16) -> CloudResult<Option<ProxyPort>> {
        Err(unsupported("pin_proxy_port"))
    }

    async fn exec(
        &self,
        _: &str,
        _: &str,
        _: Option<Vec<u8>>,
        _: Duration,
    ) -> CloudResult<ExecOutput> {
        Err(unsupported("exec"))
    }

    async fn upload(&self, _: &str, _: &str, _: Vec<u8>) -> CloudResult<u64> {
        Err(unsupported("upload"))
    }

    async fn download(&self, _: &str, _: &str, _: u64) -> CloudResult<Vec<u8>> {
        Err(unsupported("download"))
    }

    async fn save_snapshot(&self, _: &str, _: &str) -> CloudResult<SnapshotInfo> {
        Err(unsupported("save_snapshot"))
    }

    async fn snapshot(&self, _: &str) -> CloudResult<Option<SnapshotInfo>> {
        Err(unsupported("snapshot"))
    }

    async fn delete_snapshot(&self, _: &str) -> CloudResult<()> {
        Err(unsupported("delete_snapshot"))
    }

    async fn machine_limit(&self) -> CloudResult<MachineLimit> {
        Err(unsupported("machine_limit"))
    }

    async fn machine_sizes(&self) -> CloudResult<SizeOffer> {
        Err(unsupported("machine_sizes"))
    }

    async fn machine_usage(&self, _: &str) -> CloudResult<UsageReading> {
        Err(unsupported("machine_usage"))
    }

    async fn org_usage(&self, _: u64) -> CloudResult<OrgUsage> {
        Err(unsupported("org_usage"))
    }

    async fn set_secret(&self, _: &HostSecret) -> CloudResult<()> {
        Err(unsupported("set_secret"))
    }

    async fn remove_secret(&self, _: &str) -> CloudResult<()> {
        Err(unsupported("remove_secret"))
    }

    async fn attach_secrets(&self, _: &str, _: &[String]) -> CloudResult<Vec<String>> {
        Err(unsupported("attach_secrets"))
    }

    async fn detach_secrets(&self, _: &str, _: &[String]) -> CloudResult<Vec<String>> {
        Err(unsupported("detach_secrets"))
    }

    async fn balance(&self) -> CloudResult<Balance> {
        Err(unsupported("balance"))
    }
}

#[cfg(test)]
mod provision_tests;
#[cfg(test)]
mod tests;
