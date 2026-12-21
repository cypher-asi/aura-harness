//! [`VmProvider`] for [`FakeProvider`]: every call logged, answered
//! from the maps.

use std::collections::BTreeMap;
use std::time::Duration;

use async_trait::async_trait;
use aura_config::MachineSize;
use aura_core_types::VmUsage;

use super::FakeProvider;
use crate::error::{CloudError, CloudResult};
use crate::provider::{
    Balance, ExecOutput, HostSecret, MachineInfo, MachineLimit, MachineOrigin, MachineStatus,
    NewMachine, OrgUsage, SnapshotInfo, UsageReading, VmProvider,
};
use crate::proxy_port::ProxyPort;

fn status_error(op: &'static str, message: &str) -> CloudError {
    CloudError::Rpc {
        op,
        code: "FailedPrecondition".into(),
        message: message.into(),
    }
}

#[async_trait]
impl VmProvider for FakeProvider {
    async fn create(&self, spec: &NewMachine, origin: &MachineOrigin) -> CloudResult<MachineInfo> {
        self.log(format!(
            "Create({}, {origin:?}, ttl={:?})",
            spec.name, spec.delete_after_secs
        ));
        let mut state = self.state.lock();
        state.check_create(spec)?;
        let basis = state.basis(spec, origin)?;
        Ok(state.add_machine(spec, basis, self.org_key))
    }

    async fn get(&self, machine: &str) -> CloudResult<Option<MachineInfo>> {
        self.log(format!("Get({machine})"));
        #[cfg(test)]
        let interrupted = std::mem::take(&mut self.state.lock().timeout_next_get);
        #[cfg(not(test))]
        let interrupted = false;
        if interrupted || self.refuses("GetVm") {
            return Err(CloudError::Timeout {
                op: "GetVm",
                after: crate::boxd::CALL_TIMEOUT,
            });
        }
        if self.denies(machine) {
            return Err(CloudError::Rpc {
                op: "GetVm",
                code: "PermissionDenied".into(),
                message: "managed fleet request failed: HTTP 403 Forbidden".into(),
            });
        }
        let mut state = self.state.lock();
        let Some(name) = self.find_in(&state, machine) else {
            return Ok(None);
        };
        // boxd's regions keep their own machines: one asked for in
        // another region is not found there.
        let lives_in = state.machines.get(&name).map(|info| info.region.clone());
        if lives_in.as_deref() != Some(state.asked_region(machine)) {
            return Ok(None);
        }
        if let Some(left) = state.unseen.get_mut(&name) {
            *left -= 1;
            if *left == 0 {
                state.unseen.remove(&name);
            }
            return Ok(None);
        }
        // A booting machine comes up after its reads.
        if let Some(left) = state.booting.get_mut(&name) {
            *left = left.saturating_sub(1);
            if *left == 0 {
                state.booting.remove(&name);
                if let Some(info) = state.machines.get_mut(&name) {
                    info.status = MachineStatus::Running;
                }
            }
        }
        let info = state.machines.get(&name).cloned();
        if let Some(info) = &info {
            state.locate_seen(info);
        }
        Ok(info)
    }

    fn locate(&self, machine: &str, region: &str) {
        self.state
            .lock()
            .located
            .insert(machine.to_string(), region.to_string());
    }

    async fn list(&self, label_selector: &[String]) -> CloudResult<Vec<MachineInfo>> {
        self.log(format!("List({})", label_selector.join(",")));
        let state = self.state.lock();
        Ok(state
            .machines
            .values()
            .filter(|info| state.reaches(info, self.org_key))
            .filter(|info| {
                label_selector
                    .iter()
                    .all(|selector| match selector.split_once('=') {
                        Some((key, value)) => info.labels.get(key).is_some_and(|v| v == value),
                        None => info.labels.contains_key(selector.as_str()),
                    })
            })
            .cloned()
            .collect())
    }

    async fn destroy(&self, machine: &str) -> CloudResult<()> {
        self.log(format!("Destroy({machine})"));
        let mut state = self.state.lock();
        if let Some(name) = self.find_in(&state, machine) {
            if let Some(info) = state.machines.remove(&name) {
                state.retired.insert(info.id, name.clone());
            }
            state.files.retain(|(owner, _), _| *owner != name);
            state.named_proxies.remove(&name);
        }
        Ok(())
    }

    async fn rename(&self, machine: &str, new_name: &str) -> CloudResult<()> {
        self.log(format!("RenameVm({machine}, {new_name})"));
        if self.refuses("RenameVm") {
            return Err(status_error("RenameVm", "refused"));
        }
        let mut state = self.state.lock();
        let found = self
            .find_in(&state, machine)
            .and_then(|name| state.machines.remove(&name));
        let Some(mut info) = found else {
            return Err(CloudError::NotFound {
                what: "machine",
                name: machine.to_string(),
            });
        };
        let old = std::mem::replace(&mut info.name, new_name.to_string());
        state.machines.insert(new_name.to_string(), info);
        let moved: Vec<_> = state
            .files
            .keys()
            .filter(|(owner, _)| *owner == old)
            .cloned()
            .collect();
        for (owner, path) in moved {
            if let Some(bytes) = state.files.remove(&(owner, path.clone())) {
                state.files.insert((new_name.to_string(), path), bytes);
            }
        }
        Ok(())
    }

    async fn set_labels(&self, machine: &str, set: &BTreeMap<String, String>) -> CloudResult<()> {
        self.log(format!("UpdateVmLabels({machine}, {set:?})"));
        if self.refuses("UpdateVmLabels") {
            return Err(status_error("UpdateVmLabels", "refused"));
        }
        self.with_machine(machine, |info| {
            info.labels.extend(set.clone());
            Ok(())
        })
    }

    async fn hibernate(&self, machine: &str) -> CloudResult<()> {
        self.log(format!("Hibernate({machine})"));
        if self.refuses("Hibernate") {
            return Err(status_error("HibernateVm", "refused"));
        }
        self.with_machine(machine, |info| {
            info.status = MachineStatus::Hibernated;
            Ok(())
        })
    }

    async fn wake(&self, machine: &str) -> CloudResult<()> {
        self.log(format!("Wake({machine})"));
        self.with_machine(machine, |info| {
            info.status = MachineStatus::Running;
            Ok(())
        })
    }

    async fn standby(&self, machine: &str) -> CloudResult<()> {
        self.log(format!("Standby({machine})"));
        self.with_machine(machine, |info| {
            if info.status != MachineStatus::Running {
                return Err(status_error("SuspendVm", "machine is not running"));
            }
            info.status = MachineStatus::Standby;
            Ok(())
        })
    }

    async fn resize(&self, machine: &str, size: MachineSize) -> CloudResult<()> {
        self.log(format!("Resize({machine}, {size})"));
        self.with_machine(machine, |info| {
            info.vcpu = size.vcpu();
            info.memory_bytes = size.memory_bytes();
            Ok(())
        })
    }

    async fn set_auto_hibernate(&self, machine: &str, secs: u32) -> CloudResult<()> {
        self.log(format!("SetAutoHibernate({machine}, {secs})"));
        self.with_machine(machine, |_| Ok(()))
    }

    async fn set_auto_suspend(&self, machine: &str, secs: u32) -> CloudResult<()> {
        self.log(format!("SetAutoSuspend({machine}, {secs})"));
        self.with_machine(machine, |_| Ok(()))
    }

    async fn set_idle_ignore_outbound(&self, machine: &str, enabled: bool) -> CloudResult<()> {
        self.log(format!("SetIdleIgnoreOutbound({machine}, {enabled})"));
        self.with_machine(machine, |_| Ok(()))
    }

    async fn set_bot_protection(&self, machine: &str, enabled: bool) -> CloudResult<()> {
        self.log(format!("SetBotProtection({machine}, {enabled})"));
        self.with_machine(machine, |_| Ok(()))
    }

    async fn set_delete_after(&self, machine: &str, secs: u64) -> CloudResult<()> {
        self.log(format!("SetDeleteAfter({machine}, {secs})"));
        if self.refuses("SetDeleteAfter") {
            return Err(status_error("SetDeleteAfter", "refused"));
        }
        self.with_machine(machine, |_| Ok(()))
    }

    async fn pin_proxy_port(&self, machine: &str, port: u16) -> CloudResult<Option<ProxyPort>> {
        self.log(format!("PinProxyPort({machine}, {port})"));
        self.pin(machine, port)
    }

    async fn named_proxies(&self, machine: &str) -> CloudResult<Vec<crate::NamedProxy>> {
        self.list_named(machine)
    }

    async fn open_proxy(&self, machine: &str, name: &str, port: u16) -> CloudResult<String> {
        self.log(format!("OpenProxy({machine}, {name}, {port})"));
        self.open_named(machine, name, port)
    }

    async fn close_proxy(&self, machine: &str, name: &str) -> CloudResult<()> {
        self.log(format!("CloseProxy({machine}, {name})"));
        self.close_named(machine, name)
    }

    async fn exec(
        &self,
        machine: &str,
        command: &str,
        stdin: Option<Vec<u8>>,
        _timeout: Duration,
    ) -> CloudResult<ExecOutput> {
        self.log(format!("Exec({machine}, {command})"));
        let pending = {
            let state = self.state.lock();
            self.find_in(&state, machine)
                .filter(|name| state.booting.contains_key(name))
        };
        if let Some(name) = pending {
            return Err(status_error(
                "Exec",
                &format!("wake timed out: VM {name} still pending"),
            ));
        }
        let name = self.with_machine(machine, |info| {
            // Any connection through boxd wakes a sleeping machine.
            info.status = MachineStatus::Running;
            Ok(info.name.clone())
        })?;
        let handler = self.exec.lock().clone();
        Ok(handler.map_or_else(ExecOutput::default, |handler| {
            handler(&name, command, stdin.as_deref())
        }))
    }

    async fn upload(&self, machine: &str, path: &str, bytes: Vec<u8>) -> CloudResult<u64> {
        self.log(format!("Upload({machine}, {path})"));
        let name = self.with_machine(machine, |info| Ok(info.name.clone()))?;
        let time = {
            let mut state = self.state.lock();
            state.uploading += 1;
            state.most_uploading = state.most_uploading.max(state.uploading);
            state.upload_time
        };
        if let Some(time) = time {
            tokio::time::sleep(time).await;
        }
        let len = bytes.len() as u64;
        let mut state = self.state.lock();
        state.uploading -= 1;
        state.files.insert((name, path.to_string()), bytes);
        Ok(len)
    }

    async fn download(&self, machine: &str, path: &str, max_bytes: u64) -> CloudResult<Vec<u8>> {
        self.log(format!("Download({machine}, {path})"));
        let name = self.with_machine(machine, |info| Ok(info.name.clone()))?;
        let bytes = self
            .state
            .lock()
            .files
            .get(&(name, path.to_string()))
            .cloned()
            .ok_or_else(|| CloudError::NotFound {
                what: "file",
                name: path.to_string(),
            })?;
        if bytes.len() as u64 > max_bytes {
            return Err(CloudError::InvalidResponse {
                op: "DownloadFileStream",
                message: format!("{path} is above the {max_bytes} byte limit"),
            });
        }
        Ok(bytes)
    }

    async fn save_snapshot(&self, machine: &str, name: &str) -> CloudResult<SnapshotInfo> {
        self.log(format!("SaveSnapshot({machine}, {name})"));
        let vcpu = self.with_machine(machine, |info| {
            if info.status != MachineStatus::Running {
                return Err(status_error("CreateSnapshot", "machine must be running"));
            }
            Ok(info.vcpu)
        })?;
        let mut state = self.state.lock();
        let version = state.snapshots.get(name).map_or(1, |s| s.version + 1);
        let snapshot = SnapshotInfo {
            id: format!("snap-{name}-{version}"),
            name: name.to_string(),
            version,
            status: "ready".into(),
            size_bytes: 6 << 30,
            vcpu,
            failure_reason: String::new(),
        };
        state.snapshots.insert(name.to_string(), snapshot.clone());
        Ok(snapshot)
    }

    async fn snapshot(&self, name: &str) -> CloudResult<Option<SnapshotInfo>> {
        self.log(format!("Snapshot({name})"));
        Ok(self.state.lock().snapshots.get(name).cloned())
    }

    async fn delete_snapshot(&self, name: &str) -> CloudResult<()> {
        self.log(format!("DeleteSnapshot({name})"));
        self.state.lock().snapshots.remove(name);
        Ok(())
    }

    async fn machine_limit(&self) -> CloudResult<MachineLimit> {
        let state = self.state.lock();
        Ok(MachineLimit {
            count: u32::try_from(state.machines.len()).unwrap_or(u32::MAX),
            max: state.max_machines,
        })
    }

    async fn machine_sizes(&self) -> CloudResult<crate::sizes::SizeOffer> {
        self.log("MachineSizes".to_string());
        let state = self.state.lock();
        Ok(state
            .offer
            .clone()
            .unwrap_or_else(|| match state.largest_size {
                Some(largest) => crate::sizes::SizeOffer::up_to(largest, &[]),
                None => crate::sizes::SizeOffer::default(),
            }))
    }

    async fn machine_usage(&self, machine: &str) -> CloudResult<UsageReading> {
        self.log(format!("Usage({machine})"));
        let state = self.state.lock();
        if state.deny_usage {
            return Err(CloudError::Rpc {
                op: "GetVmUsage",
                code: "PermissionDenied".into(),
                message: "org owners and admins only".into(),
            });
        }
        let name = self
            .find_in(&state, machine)
            .or_else(|| state.retired.get(machine).cloned())
            .unwrap_or_else(|| machine.to_string());
        let mut usage = state.usage.get(&name).copied().unwrap_or_default();
        // A machine that still exists is never complete.
        if state.machines.contains_key(&name) {
            usage.complete = false;
        }
        Ok(UsageReading {
            usage,
            currency: "eur".into(),
        })
    }

    async fn org_usage(&self, _since_ms: u64) -> CloudResult<OrgUsage> {
        let state = self.state.lock();
        if state.deny_usage {
            return Err(CloudError::Rpc {
                op: "GetOrgUsage",
                code: "PermissionDenied".into(),
                message: "org owners and admins only".into(),
            });
        }
        let machines: Vec<(String, VmUsage)> = state
            .usage
            .iter()
            .map(|(name, usage)| (name.clone(), *usage))
            .collect();
        Ok(OrgUsage {
            total_cost_micro: machines.iter().map(|(_, u)| u.cost_micro).sum(),
            currency: "eur".into(),
            complete: false,
            machines,
        })
    }

    async fn set_secret(&self, secret: &HostSecret) -> CloudResult<()> {
        self.log(format!(
            "SetSecret({}, {})",
            secret.name,
            secret.domains.join(",")
        ));
        self.state
            .lock()
            .secrets
            .insert(secret.name.clone(), secret.clone());
        Ok(())
    }

    async fn remove_secret(&self, name: &str) -> CloudResult<()> {
        self.log(format!("RemoveSecret({name})"));
        self.state.lock().secrets.remove(name);
        Ok(())
    }

    async fn attach_secrets(&self, machine: &str, names: &[String]) -> CloudResult<Vec<String>> {
        self.log(format!("AttachSecrets({machine}, {})", names.join(",")));
        let mut state = self.state.lock();
        let Some(name) = self.find_in(&state, machine) else {
            return Err(CloudError::NotFound {
                what: "machine",
                name: machine.to_string(),
            });
        };
        let listed = state.machine_secrets.entry(name).or_default();
        for secret in names {
            if !listed.contains(secret) {
                listed.push(secret.clone());
            }
        }
        Ok(listed.clone())
    }

    async fn detach_secrets(&self, machine: &str, names: &[String]) -> CloudResult<Vec<String>> {
        self.log(format!("DetachSecrets({machine}, {})", names.join(",")));
        let mut state = self.state.lock();
        let Some(name) = self.find_in(&state, machine) else {
            return Err(CloudError::NotFound {
                what: "machine",
                name: machine.to_string(),
            });
        };
        let listed = state.machine_secrets.entry(name).or_default();
        listed.retain(|secret| !names.contains(secret));
        Ok(listed.clone())
    }

    async fn balance(&self) -> CloudResult<Balance> {
        Ok(Balance {
            currency: "eur".into(),
            balance_micro: 27_100_000,
        })
    }
}
