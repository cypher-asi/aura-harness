//! Bringing back a node boxd's proxy keeps failing to reach.
//!
//! A proxy 502 says nothing of where the node is. Asked through boxd's
//! own API (which never goes through the proxy), the machine says whether
//! its node answers there. When it doesn't, the node died or never came
//! up (a build that starts for `--help` but not as a server, say): it is
//! started again and claimed, since a node starts unclaimed. When it does
//! answer there, its domain may point elsewhere (boxd follows whatever
//! listens on a common port, [`crate::proxy_port`]), so it is pinned to the
//! node again. Only a domain pinned to the node already leaves the proxy
//! itself lost: nothing here can mend that, and the agent needs moving to a
//! new machine.
//!
//! A machine boxd rebooted (to resize it, or to start it from stopped)
//! comes back without the node its snapshot had running, but with that
//! node's claim socket on disk, so a claim is refused. One that runs no
//! agent (the merge queue runner's) has its node asked the same way and
//! started when it doesn't answer ([`VmFleet::start_node_unless_up`]).

use super::{VmFleet, CLAIM_TIMEOUT};
use crate::error::{CloudError, CloudResult};
use crate::machine_env::NODE_PORT;
use crate::proxy_port::ProxyPort;
use crate::snapshots::{START_NODE, STOP_NODE};
use std::time::Duration;

/// What the node's machine says of it, asked past the proxy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Revival {
    /// The node didn't answer on its machine: it was started again and
    /// claimed.
    Restarted,
    /// The node answers on its machine, but its domain wasn't pinned to it
    /// (where it pointed, when boxd said): it is now.
    Repinned(Option<ProxyPort>),
    /// The node answers on its machine and its domain was pinned to it:
    /// only boxd's proxy can't reach it.
    ProxyOnly,
}

/// Asks the node on its own machine whether it answers.
const LOCAL_HEALTH: &str = "set -a; . /etc/aura/machine.env; set +a; \
curl -fsS --max-time 5 \"http://127.0.0.1:${AURA_LISTEN_ADDR##*:}/health\" >/dev/null";

/// Longest a check or a restart may take.
const REVIVE_TIMEOUT: Duration = Duration::from_secs(150);

impl VmFleet {
    /// Ask `agent`'s machine, past boxd's proxy, whether its node answers;
    /// pin its domain to it again when it does, start it again and claim
    /// it when it doesn't.
    ///
    /// # Errors
    ///
    /// When the machine is gone, can't be reached through boxd's API
    /// either, boxd doesn't pin its domain, or its node won't start (the
    /// error then holds the end of its log).
    pub async fn revive_node(&self, agent: &str) -> CloudResult<Revival> {
        let machine = self.machine_of(agent)?;
        let health = self
            .provider()
            .exec(&machine, LOCAL_HEALTH, None, REVIVE_TIMEOUT)
            .await?;
        if health.success() {
            let before = self.pin_agent_domain(agent, &machine).await?;
            if before.is_some_and(|was| was.is_pinned_to(NODE_PORT)) {
                tracing::warn!(%agent, %machine, "the node answers on its machine and its domain is pinned to it; boxd's proxy can't reach it");
                return Ok(Revival::ProxyOnly);
            }
            tracing::warn!(%agent, %machine, "the node answers on its machine; its domain is pinned to it again");
            return Ok(Revival::Repinned(before));
        }
        tracing::warn!(%agent, %machine, "the node doesn't answer on its machine; starting it again");
        self.restart_on(agent, &machine).await?;
        Ok(Revival::Restarted)
    }

    /// Stop `agent`'s node, start it again and claim it: its store is
    /// opened afresh, as after its disk filled up.
    ///
    /// # Errors
    ///
    /// When the machine is gone, its node won't start (the error then
    /// holds the end of its log), or the claim fails.
    pub async fn restart_node(&self, agent: &str) -> CloudResult<()> {
        let machine = self.machine_of(agent)?;
        tracing::warn!(%agent, %machine, "restarting the node");
        self.restart_on(agent, &machine).await
    }

    /// The name of `agent`'s machine.
    fn machine_of(&self, agent: &str) -> CloudResult<String> {
        self.view(agent)
            .map(|view| view.machine.name)
            .ok_or_else(|| CloudError::NotFound {
                what: "machine",
                name: agent.to_string(),
            })
    }

    /// Start the node on `machine` unless it answers there already.
    /// Returns whether it was started; the hub claims it next.
    ///
    /// # Errors
    ///
    /// When boxd can't run the check, or the node won't start (the error
    /// then holds the end of its log).
    pub async fn start_node_unless_up(&self, machine: &str) -> CloudResult<bool> {
        if self.node_answers(machine).await? {
            return Ok(false);
        }
        self.start_node_on(machine).await?;
        Ok(true)
    }

    /// Whether the node on `machine` answers its health check there.
    ///
    /// # Errors
    ///
    /// When boxd can't run the check.
    pub async fn node_answers(&self, machine: &str) -> CloudResult<bool> {
        let health = self
            .provider()
            .exec(machine, LOCAL_HEALTH, None, REVIVE_TIMEOUT)
            .await?;
        Ok(health.success())
    }

    /// Stop the node on `machine`, if one runs, and start it again.
    async fn start_node_on(&self, machine: &str) -> CloudResult<()> {
        let restart = format!("{STOP_NODE}; {START_NODE}");
        let out = self
            .provider()
            .exec(machine, &restart, None, REVIVE_TIMEOUT)
            .await?;
        if !out.success() {
            return Err(CloudError::ExecFailed {
                machine: machine.to_string(),
                command: "start the node again".into(),
                exit_code: out.exit_code,
                stderr: out.stderr_summary(600),
            });
        }
        Ok(())
    }

    /// Stop and start the node on `machine`, `agent`'s, and claim it.
    async fn restart_on(&self, agent: &str, machine: &str) -> CloudResult<()> {
        self.start_node_on(machine).await?;
        let gate = self.claim_gate(agent);
        let _one = gate.lock().await;
        tokio::time::timeout(CLAIM_TIMEOUT, self.claim(agent, &[]))
            .await
            .map_err(|_| CloudError::Timeout {
                op: "claim the restarted node",
                after: CLAIM_TIMEOUT,
            })??;
        Ok(())
    }
}
