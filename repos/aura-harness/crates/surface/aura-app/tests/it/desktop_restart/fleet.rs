//! File-backed fleet controls shared by the parent and the restarted desktop.

use std::{collections::BTreeMap, io::ErrorKind, path::PathBuf, sync::Arc, time::Duration};

use async_trait::async_trait;
use aura_config::BoxdToken;
use aura_core_protocol::cloud::{NodeClaim, NodeClaimed};
use aura_engine_cloud::provider::{BootstrappedAgent, ManagedBootstrap};
use aura_engine_cloud::{
    Balance, CloudError, CloudResult, ExecOutput, FakeProvider, HostSecret, MachineInfo,
    MachineLimit, MachineOrigin, MachineStatus, NewMachine, OrgUsage, ProxyPort, SnapshotInfo,
    UsageReading, VmProvider,
};
use tokio::{fs, io::AsyncWriteExt};
use uuid::Uuid;

pub(super) const MACHINE: &str = "aura-re36-0001";

pub(super) fn provider(root: PathBuf, base: String) -> Arc<dyn VmProvider> {
    let fake = FakeProvider::new();
    fake.insert_machine(MachineInfo {
        id: MACHINE.into(),
        name: MACHINE.into(),
        status: MachineStatus::Running,
        region: String::new(),
        vcpu: 2,
        memory_bytes: 4 << 30,
        disk_bytes: 100 << 30,
        domain: base.clone(),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: true,
        shared: false,
        // Both desktop processes must see the same managed allocation.
        labels: BTreeMap::from([
            ("aura.owner".into(), "restart-owner".into()),
            (
                "aura.agent".into(),
                std::fs::read_to_string(root.join("agent")).expect("seeded agent"),
            ),
            ("aura.generation".into(), "c".repeat(64)),
        ]),
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: 0,
    });
    Arc::new(Fleet { root, base, fake })
}

struct Fleet {
    root: PathBuf,
    base: String,
    fake: FakeProvider,
}

impl Fleet {
    async fn log(&self, event: &str) {
        let mut file = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(self.root.join("fleet"))
            .await
            .expect("open fleet log");
        file.write_all(format!("{event}\n").as_bytes())
            .await
            .expect("append fleet event");
        file.flush().await.expect("flush fleet event");
    }

    async fn get_machine(&self, machine: &str) -> CloudResult<Option<MachineInfo>> {
        let credential = fs::read_to_string(self.root.join("credential"))
            .await
            .expect("read fleet credential");
        if credential.trim() == "expired" {
            self.log("expired").await;
            // ManagedProvider maps an ordinary HTTP 401 to Auth, not FreshSignInRequired.
            return Err(CloudError::Auth(
                "managed fleet get rejected the session (HTTP 401)".into(),
            ));
        }
        if fs::try_exists(self.root.join("offline"))
            .await
            .expect("check offline marker")
        {
            self.log("unavailable").await;
            return Err(CloudError::Timeout {
                op: "get",
                after: Duration::from_secs(1),
            });
        }
        let mut info = self.fake.machine(machine);
        if let Some(info) = &mut info {
            if fs::try_exists(self.root.join("stopped"))
                .await
                .expect("check stopped marker")
            {
                self.log("stopped").await;
                info.status = MachineStatus::Stopped;
            } else {
                info.status = MachineStatus::Running;
            }
        }
        Ok(info)
    }

    async fn wake_machine(&self, machine: &str) -> CloudResult<()> {
        self.fake.wake(machine).await?;
        match fs::remove_file(self.root.join("stopped")).await {
            Ok(()) => (),
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => panic!("remove stopped marker: {e}"),
        }
        self.log("wake").await;
        Ok(())
    }
}

// Expand before async_trait so delegated methods get the same lifetime transformation.
macro_rules! fleet_provider {
    ($($method:ident($($arg:ident: $ty:ty),*) -> $result:ty;)*) => {
        #[async_trait]
        impl VmProvider for Fleet {
            fn managed_bootstrap(&self) -> Option<&dyn ManagedBootstrap> { Some(self) }
            async fn get(&self, machine: &str) -> CloudResult<Option<MachineInfo>> { self.get_machine(machine).await }
            async fn wake(&self, machine: &str) -> CloudResult<()> { self.wake_machine(machine).await }
            $(async fn $method(&self, $($arg: $ty),*) -> CloudResult<$result> { self.fake.$method($($arg),*).await })*
        }
    };
}

fleet_provider! {
    create(spec: &NewMachine, origin: &MachineOrigin) -> MachineInfo;
    list(labels: &[String]) -> Vec<MachineInfo>;
    destroy(machine: &str) -> ();
    rename(machine: &str, name: &str) -> ();
    set_labels(machine: &str, labels: &BTreeMap<String, String>) -> ();
    hibernate(machine: &str) -> ();
    standby(machine: &str) -> ();
    set_auto_hibernate(machine: &str, secs: u32) -> ();
    set_auto_suspend(machine: &str, secs: u32) -> ();
    set_idle_ignore_outbound(machine: &str, enabled: bool) -> ();
    set_bot_protection(machine: &str, enabled: bool) -> ();
    set_delete_after(machine: &str, secs: u64) -> ();
    pin_proxy_port(machine: &str, port: u16) -> Option<ProxyPort>;
    exec(machine: &str, command: &str, stdin: Option<Vec<u8>>, timeout: Duration) -> ExecOutput;
    upload(machine: &str, path: &str, bytes: Vec<u8>) -> u64;
    download(machine: &str, path: &str, max_bytes: u64) -> Vec<u8>;
    save_snapshot(machine: &str, name: &str) -> SnapshotInfo;
    snapshot(name: &str) -> Option<SnapshotInfo>;
    delete_snapshot(name: &str) -> ();
    machine_limit() -> MachineLimit;
    machine_usage(machine: &str) -> UsageReading;
    org_usage(since_ms: u64) -> OrgUsage;
    set_secret(secret: &HostSecret) -> ();
    remove_secret(name: &str) -> ();
    balance() -> Balance;
}

#[async_trait]
impl ManagedBootstrap for Fleet {
    async fn reclaim(
        &self,
        machine: &MachineInfo,
        agent: &str,
    ) -> CloudResult<(BoxdToken, NodeClaimed)> {
        assert_eq!(machine.name, MACHINE);
        assert_eq!(machine.labels["aura.agent"], agent);
        self.log("claim").await;
        let claim = NodeClaim {
            node_id: MACHINE.into(),
            node_token: Uuid::new_v4().to_string(),
            mesh_token: "mesh-token-for-tests-0123".into(),
            role: None,
            expires_in_secs: None,
            seal: Vec::new(),
            owner: None,
            plans: Vec::new(),
            git: None,
            public_url: None,
            vault_env: Vec::new(),
        };
        let error = |err: reqwest::Error| CloudError::Node {
            node: MACHINE.into(),
            op: "reclaim",
            message: err.to_string(),
        };
        let claimed = reqwest::Client::new()
            .post(format!("{}/test-claim", self.base))
            .timeout(Duration::from_secs(10))
            .json(&claim)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(error)?
            .json()
            .await
            .map_err(error)?;
        Ok((BoxdToken::new(claim.node_token), claimed))
    }

    async fn cancel(&self, _: &MachineInfo) -> CloudResult<()> {
        panic!("restart must not cancel the machine")
    }
    async fn gateway_token(&self, _: &MachineInfo) -> CloudResult<BoxdToken> {
        panic!("unexpected gateway token request")
    }
    async fn bootstrap(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &str,
        _: Option<&str>,
    ) -> CloudResult<BootstrappedAgent> {
        panic!("restart must not allocate a machine")
    }
}
