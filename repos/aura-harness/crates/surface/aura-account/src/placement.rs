//! A cloud-hosted account runs directly on its cloud machine. When the
//! account hub lives on a workstation its coordinator goes through the
//! existing cloud placement/recall path. Both retain one record.
use super::Shared;
use aura_client::Location;
use aura_ui::{host::PlacementView, UiEvent};
use std::{io::Write, path::Path};
use uuid::Uuid;

pub(super) struct Host {
    local_key: Option<String>,
}

impl Host {
    pub fn cloud() -> Self {
        Self { local_key: None }
    }
    pub fn workstation(dir: &Path) -> anyhow::Result<Self> {
        let key = Uuid::new_v4().to_string();
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(key.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(dir.join("native-local-control"))?;
        Ok(Self {
            local_key: Some(key),
        })
    }
    pub fn is_workstation(&self) -> bool {
        self.local_key.is_some()
    }
    pub fn owns(&self, key: &str) -> bool {
        use subtle::ConstantTimeEq;
        self.local_key
            .as_ref()
            .is_some_and(|k| k.as_bytes().ct_eq(key.as_bytes()).into())
    }
}

pub fn event(agent: &str, location: Location) -> UiEvent {
    UiEvent::SetPlacement {
        agent_id: agent.into(),
        placement: match location {
            Location::Cloud => PlacementView::Cloud,
            Location::Local => PlacementView::Local,
        },
    }
}

pub async fn start(svc: &Shared, agent: String) {
    if svc.host.is_workstation() && !agent.is_empty() {
        let desired = svc.journal.lock().await.desired;
        let _ = svc.events.send(event(&agent, desired)).await;
    }
}

pub fn configured(dir: &Path) -> anyhow::Result<Host> {
    match std::env::var("AURA_ACCOUNT_HOST").as_deref() {
        Ok("workstation") => Host::workstation(dir),
        Ok("cloud") | Err(_) => Ok(Host::cloud()),
        Ok(_) => anyhow::bail!("AURA_ACCOUNT_HOST must be cloud or workstation"),
    }
}
