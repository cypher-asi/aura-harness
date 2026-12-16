//! A cloud node's preview links: the keeper the preview tools publish
//! to, a token gate ([`gate`]) in front of each link, and what the hub is
//! told ([`NodePreviews::wanted`]) and answers ([`NodePreviews::set_routes`]).
//!
//! ## Flow
//!
//! `publish_port` checks the port answers, opens a gate on a port of its
//! own with a fresh token and bumps [`NodePreviews::subscribe`]; the hub
//! socket's watch sends the whole set as `MeshFrame::Previews`; the hub
//! opens a boxd proxy to each gate and answers `MeshFrame::PreviewRoutes`;
//! the publish, waiting meanwhile, returns the link.
//!
//! ## Invariants
//!
//! - Each link has exactly one gate, alive while the link is; dropping
//!   the link (unpublish, a port closed for [`MISSES_TO_DROP`] sweeps)
//!   stops its gate, so its proxy answers no more even before the hub
//!   closes it.
//! - Links live in memory: a restarted node has none and its first frame
//!   tells the hub so.
//!
//! [`MISSES_TO_DROP`]: aura_exec_tools::preview::MISSES_TO_DROP

pub(crate) mod gate;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use async_trait::async_trait;
use aura_core_protocol::cloud::{MeshPreview, PreviewRoute};
use aura_core_types::preview::{PreviewLabel, PreviewLink, PreviewToken};
use aura_core_types::AgentId;
use aura_exec_tools::preview::{
    answering, BoardEntry, BoardLimits, PortProbe, PreviewBoard, PreviewKeeper, TcpProbe,
    SWEEP_EVERY,
};
use parking_lot::Mutex;
use tokio::sync::watch;

/// How long a publish waits for the hub to open its link.
const ROUTE_WAIT: Duration = Duration::from_secs(20);

/// What a link not opened yet shows instead of a URL.
const PENDING_URL: &str = "(not open yet)";

/// What a link not opened yet says.
const PENDING_NOTE: &str =
    "the app opens it once it is connected to this machine; read it with published_ports";

/// A link's gate: its token, its port, and the task serving it, stopped
/// when the gate is dropped.
struct Gate {
    token: PreviewToken,
    gate_port: u16,
    config: Arc<gate::GateConfig>,
    task: tokio::task::AbortHandle,
}

impl Drop for Gate {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Default)]
struct Inner {
    board: Option<PreviewBoard>,
    gates: BTreeMap<PreviewLabel, Gate>,
    routes: HashMap<PreviewLabel, String>,
}

impl Inner {
    fn board(&mut self) -> &mut PreviewBoard {
        self.board.get_or_insert_with(|| {
            let mut board = PreviewBoard::new(BoardLimits::MACHINE);
            board.reserve(aura_engine_cloud::machine_env::NODE_PORT);
            board
        })
    }

    /// The link of `entry`: its URL once the hub opened it.
    fn link(&self, entry: &BoardEntry) -> PreviewLink {
        let opened = self
            .gates
            .get(&entry.label)
            .zip(self.routes.get(&entry.label))
            .map(|(gate, domain)| {
                PreviewRoute {
                    label: entry.label.clone(),
                    domain: domain.clone(),
                }
                .url(&gate.token)
            });
        PreviewLink {
            label: entry.label.clone(),
            port: entry.port,
            agent_id: entry.agent.to_hex(),
            note: opened.is_none().then(|| PENDING_NOTE.to_string()),
            url: opened.unwrap_or_else(|| PENDING_URL.to_string()),
        }
    }

    /// Stop `label`'s gate and forget its route.
    fn close(&mut self, label: &PreviewLabel) {
        if let Some(gate) = self.gates.remove(label) {
            self.board().release(gate.gate_port);
        }
        self.routes.remove(label);
    }
}

/// The node's preview links.
pub(crate) struct NodePreviews {
    inner: Mutex<Inner>,
    /// Bumped when the set the hub should open changes.
    wanted: watch::Sender<u64>,
    /// Bumped when the hub says where it opened links.
    routes: watch::Sender<u64>,
    probe: Arc<dyn PortProbe>,
    /// Where gates listen: every interface, for boxd's proxy.
    bind_ip: IpAddr,
    route_wait: Duration,
    sweeping: AtomicBool,
    me: Weak<NodePreviews>,
}

impl NodePreviews {
    /// The keeper of a cloud node: gates on every interface.
    pub(crate) fn new() -> Arc<Self> {
        Self::with(
            Arc::new(TcpProbe),
            IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            ROUTE_WAIT,
        )
    }

    /// A keeper probing with `probe`, its gates on `bind_ip`, a publish
    /// waiting `route_wait` for its route.
    pub(crate) fn with(
        probe: Arc<dyn PortProbe>,
        bind_ip: IpAddr,
        route_wait: Duration,
    ) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            inner: Mutex::new(Inner::default()),
            wanted: watch::channel(0).0,
            routes: watch::channel(0).0,
            probe,
            bind_ip,
            route_wait,
            sweeping: AtomicBool::new(false),
            me: me.clone(),
        })
    }

    /// Wakes whenever the set the hub should open changes.
    pub(crate) fn subscribe(&self) -> watch::Receiver<u64> {
        self.wanted.subscribe()
    }

    /// Every link the hub should open, with its gate and token.
    pub(crate) fn wanted(&self) -> Vec<MeshPreview> {
        let mut inner = self.inner.lock();
        let entries: Vec<BoardEntry> = inner.board().entries().cloned().collect();
        entries
            .into_iter()
            .filter_map(|entry| {
                let gate = inner.gates.get(&entry.label)?;
                Some(MeshPreview {
                    label: entry.label.clone(),
                    port: entry.port,
                    gate_port: gate.gate_port,
                    agent_id: entry.agent.to_hex(),
                    token: gate.token.clone(),
                })
            })
            .collect()
    }

    /// Take where the hub opened the links, the whole set.
    pub(crate) fn set_routes(&self, routes: Vec<PreviewRoute>) {
        {
            let mut inner = self.inner.lock();
            inner.routes = routes
                .into_iter()
                .filter(|route| !route.domain.trim().is_empty())
                .map(|route| (route.label, route.domain))
                .collect();
        }
        self.routes.send_modify(|version| *version += 1);
    }

    fn changed(&self) {
        self.wanted.send_modify(|version| *version += 1);
    }

    /// Probe every published port once and drop the links whose port
    /// stopped answering; returns those dropped.
    pub(crate) async fn sweep(&self) -> Vec<BoardEntry> {
        let ports = self.inner.lock().board().ports();
        if ports.is_empty() {
            return Vec::new();
        }
        let open = answering(self.probe.as_ref(), ports).await;
        let dropped = {
            let mut inner = self.inner.lock();
            let dropped = inner.board().sweep(&|port| open.contains(&port));
            for entry in &dropped {
                inner.close(&entry.label);
            }
            dropped
        };
        if !dropped.is_empty() {
            self.changed();
        }
        dropped
    }

    /// Start the sweep unless it runs; it ends once no link is left.
    fn ensure_sweep(&self) {
        if self.sweeping.swap(true, Ordering::AcqRel) {
            return;
        }
        let me = self.me.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(SWEEP_EVERY).await;
                let Some(previews) = me.upgrade() else {
                    return;
                };
                for gone in previews.sweep().await {
                    tracing::info!(label = %gone.label, port = gone.port, "dropped a preview link whose port stopped answering");
                }
                if previews.is_empty() {
                    previews.sweeping.store(false, Ordering::Release);
                    if previews.is_empty() || previews.sweeping.swap(true, Ordering::AcqRel) {
                        return;
                    }
                }
            }
        });
    }

    fn is_empty(&self) -> bool {
        self.inner.lock().board().entries().next().is_none()
    }

    /// Open a gate for `label` forwarding to `port`: bound before the
    /// board is touched, since binding awaits.
    async fn open_gate(&self, label: &PreviewLabel, port: u16) -> Result<Gate, String> {
        let listener = tokio::net::TcpListener::bind((self.bind_ip, 0))
            .await
            .map_err(|err| format!("couldn't open a gate for `{label}`: {err}"))?;
        let gate_port = listener
            .local_addr()
            .map_err(|err| format!("couldn't open a gate for `{label}`: {err}"))?
            .port();
        let token = PreviewToken::generate();
        let config = Arc::new(gate::GateConfig::new(label.clone(), &token, port));
        let task = tokio::spawn(gate::serve(listener, Arc::clone(&config))).abort_handle();
        Ok(Gate {
            token,
            gate_port,
            config,
            task,
        })
    }

    /// Wait up to the route wait for the hub to open `label`; the link,
    /// opened or not.
    async fn link_when_routed(&self, label: &PreviewLabel) -> Result<PreviewLink, String> {
        let mut routes = self.routes.subscribe();
        let deadline = tokio::time::Instant::now() + self.route_wait;
        loop {
            let link = {
                let mut inner = self.inner.lock();
                let entry = inner.board().get(label).cloned();
                entry.map(|entry| inner.link(&entry))
            };
            let Some(link) = link else {
                return Err(format!("`{label}` was taken down as it was published"));
            };
            if link.note.is_none() {
                return Ok(link);
            }
            match tokio::time::timeout_at(deadline, routes.changed()).await {
                Ok(Ok(())) => {}
                _ => return Ok(link),
            }
        }
    }
}

#[async_trait]
impl PreviewKeeper for NodePreviews {
    async fn publish(
        &self,
        agent: AgentId,
        label: PreviewLabel,
        port: u16,
    ) -> Result<PreviewLink, String> {
        if !self.probe.answers(port).await {
            return Err(format!(
                "nothing answers on port {port}: start the server first (run_command with \
                 background: true), then publish it"
            ));
        }
        let has_gate = self.inner.lock().gates.contains_key(&label);
        let fresh = if has_gate {
            None
        } else {
            Some(self.open_gate(&label, port).await?)
        };
        {
            let mut inner = self.inner.lock();
            inner
                .board()
                .publish(agent, label.clone(), port)
                .map_err(|err| err.to_string())?;
            if let Some(gate) = inner.gates.get(&label) {
                gate.config.upstream.store(port, Ordering::Release);
            } else if let Some(gate) = fresh {
                inner.board().reserve(gate.gate_port);
                inner.gates.insert(label.clone(), gate);
            } else {
                let _ = inner.board().unpublish(agent, &label);
                return Err(format!("`{label}` changed as it was published; try again"));
            }
        }
        self.changed();
        self.ensure_sweep();
        self.link_when_routed(&label).await
    }

    async fn unpublish(&self, agent: AgentId, label: &PreviewLabel) -> Result<(), String> {
        {
            let mut inner = self.inner.lock();
            inner
                .board()
                .unpublish(agent, label)
                .map_err(|err| err.to_string())?;
            inner.close(label);
        }
        self.changed();
        Ok(())
    }

    fn list(&self, agent: AgentId) -> Vec<PreviewLink> {
        let mut inner = self.inner.lock();
        let entries = inner.board().of(agent);
        entries.iter().map(|entry| inner.link(entry)).collect()
    }
}
