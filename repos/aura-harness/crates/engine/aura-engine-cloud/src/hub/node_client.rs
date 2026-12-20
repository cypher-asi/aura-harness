//! The hub's HTTP client for one cloud node.
//!
//! Every call carries the node token from the fleet's claim and its own
//! timeout. The node's address is its boxd HTTPS domain. A client made
//! with [`NodeClient::renewable`] follows the fleet's renewals of its
//! token (`docs/cloud-isolation.md` I6).

use std::time::Duration;

use crate::fleet::NodeToken;
use crate::{CloudError, CloudResult};
use aura_agent::checkpoint::SessionCheckpoint;
use aura_config::BoxdToken;
use aura_core_protocol::cloud::{
    HostStats, MeshMail, SealResponse, SessionSaved, SessionStarted, SyncImport, SyncImported,
    TracePage, WorkspacePatch,
};
use aura_core_types::{AgentId, ErrorChain, RecordEntry};
use serde::Deserialize;

pub use asset::{ASSET_JSON_LIMIT, ASSET_PATH, ASSET_TIMEOUT};
pub use file_part::{FilePart, MAX_FILE_PART};

/// Limit on ordinary node calls.
pub const NODE_TIMEOUT: Duration = Duration::from_secs(30);
/// Largest record page asked for.
pub const PAGE: usize = 500;

/// A client for one node.
#[derive(Clone)]
pub struct NodeClient {
    node: String,
    base: String,
    token: NodeToken,
    http: reqwest::Client,
    incumbent_only: bool,
    /// Set when calls go over boxd's exec API ([`Self::over_exec`])
    exec: Option<over_exec::ExecRoute>,
}

impl std::fmt::Debug for NodeClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeClient")
            .field("node", &self.node)
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
struct Head {
    head_seq: u64,
}

/// One entry of a directory listed on a node (`GET /api/files`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FileEntry {
    /// File name
    pub name: String,
    /// Whether it is a directory
    pub is_dir: bool,
}

#[derive(Deserialize)]
struct Listing {
    entries: Vec<FileEntry>,
}

#[derive(Deserialize)]
struct FileText {
    content: String,
}

impl NodeClient {
    /// A client for node `node` at `base` (`https://<name>.boxd.sh`).
    #[must_use]
    pub fn new(node: impl Into<String>, base: impl Into<String>, token: BoxdToken) -> Self {
        Self::renewable(node, base, NodeToken::new(token))
    }

    /// A client for node `node` at `base` calling with `token`, whichever
    /// token the fleet's latest claim swapped into it.
    #[must_use]
    pub fn renewable(node: impl Into<String>, base: impl Into<String>, token: NodeToken) -> Self {
        Self {
            node: node.into(),
            base: base.into().trim_end_matches('/').to_string(),
            token,
            http: reqwest::Client::builder()
                .timeout(NODE_TIMEOUT)
                .build()
                .unwrap_or_default(),
            incumbent_only: false,
            exec: None,
        }
    }

    /// The node id.
    #[must_use]
    pub fn node(&self) -> &str {
        &self.node
    }

    /// The node's base URL.
    #[must_use]
    pub fn base(&self) -> &str {
        &self.base
    }

    /// The node token now, for the run stream.
    #[must_use]
    pub fn token(&self) -> BoxdToken {
        self.token.current()
    }

    pub(super) fn fail(&self, op: &'static str, message: impl std::fmt::Display) -> CloudError {
        CloudError::Node {
            node: self.node.clone(),
            op,
            message: message.to_string(),
        }
    }

    /// A `method` call to `path` on the node, with its token.
    pub(super) fn authed(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        (self.http.request(method, format!("{}{path}", self.base)))
            .bearer_auth(self.token.current().expose())
    }

    /// Whether the node answers `/health`.
    pub async fn healthy(&self) -> bool {
        if let Some(route) = &self.exec {
            return self.healthy_over_exec(route).await;
        }
        self.http
            .get(format!("{}/health", self.base))
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .is_ok_and(|r| r.status().is_success())
    }

    /// The node's head for `agent`.
    ///
    /// # Errors
    ///
    /// When the call fails.
    pub async fn head(&self, agent: AgentId) -> CloudResult<u64> {
        let head: Head = self
            .read(
                "head",
                self.http
                    .get(format!("{}/agents/{}/head", self.base, agent.to_hex())),
            )
            .await?;
        Ok(head.head_seq)
    }

    /// Up to [`PAGE`] entries of `agent` from `from_seq`.
    ///
    /// # Errors
    ///
    /// When the call fails.
    pub async fn record(&self, agent: AgentId, from_seq: u64) -> CloudResult<Vec<RecordEntry>> {
        self.read(
            "record",
            self.http
                .get(format!("{}/agents/{}/record", self.base, agent.to_hex()))
                .query(&[
                    ("from_seq", from_seq.to_string()),
                    ("limit", PAGE.to_string()),
                ]),
        )
        .await
    }

    /// Seed the node with entries.
    ///
    /// # Errors
    ///
    /// When the node refuses the page.
    pub async fn import(&self, import: &SyncImport) -> CloudResult<SyncImported> {
        self.read(
            "import",
            self.http
                .post(format!("{}/v1/sync/import", self.base))
                .json(import),
        )
        .await
    }

    /// Seal `agent` on the node.
    ///
    /// # Errors
    ///
    /// When the call fails.
    pub async fn seal(&self, agent: AgentId) -> CloudResult<SealResponse> {
        self.read(
            "seal",
            self.http
                .post(format!("{}/v1/sync/seal/{}", self.base, agent.to_hex())),
        )
        .await
    }

    /// Make `checkpoint` `agent`'s current session on the node, so its
    /// next run there continues it.
    ///
    /// # Errors
    ///
    /// When the node refuses it (sealed, or past the node's record).
    pub async fn put_session(
        &self,
        agent: AgentId,
        checkpoint: &SessionCheckpoint,
    ) -> CloudResult<SessionSaved> {
        self.read(
            "session",
            self.http
                .put(format!("{}/v1/sync/session/{}", self.base, agent.to_hex()))
                .json(checkpoint),
        )
        .await
    }

    /// `agent`'s current session on the node, if it has one.
    ///
    /// # Errors
    ///
    /// When the call fails.
    pub async fn session(&self, agent: AgentId) -> CloudResult<Option<SessionCheckpoint>> {
        self.read(
            "session",
            self.http
                .get(format!("{}/v1/sync/session/{}", self.base, agent.to_hex())),
        )
        .await
    }

    /// `agent`'s newest trace runs on the node, whole.
    ///
    /// # Errors
    ///
    /// When the call fails.
    pub async fn traces(&self, agent: AgentId) -> CloudResult<TracePage> {
        self.read(
            "traces",
            self.http
                .get(format!("{}/v1/sync/traces", self.base))
                .query(&[("agent", agent.to_hex())]),
        )
        .await
    }

    /// Start a new session for `agent` on the node.
    ///
    /// # Errors
    ///
    /// When the call fails.
    pub async fn new_session(&self, agent: AgentId) -> CloudResult<SessionStarted> {
        self.read(
            "new session",
            self.http.post(format!(
                "{}/v1/sync/session/{}/new",
                self.base,
                agent.to_hex()
            )),
        )
        .await
    }

    /// The node's host stats.
    ///
    /// # Errors
    ///
    /// When the call fails.
    pub async fn host(&self) -> CloudResult<HostStats> {
        self.read("host", self.http.get(format!("{}/v1/host", self.base)))
            .await
    }

    /// What directory `dir` holds on the node; nothing when it is gone.
    /// Dot entries and build output directories are left out.
    ///
    /// # Errors
    ///
    /// When the call fails or the node refuses the path.
    pub async fn list_files(&self, dir: &str) -> CloudResult<Vec<FileEntry>> {
        let request = self
            .http
            .get(format!("{}/api/files", self.base))
            .query(&[("path", dir), ("depth", "1")])
            .bearer_auth(self.token.current().expose());
        let response = self.send_through("list files", request).await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(Vec::new());
        }
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(self.fail("list files", failure_text(&self.node, status, &body)));
        }
        let listing: Listing = response
            .json()
            .await
            .map_err(|err| self.fail("list files", ErrorChain(&err)))?;
        Ok(listing.entries)
    }

    /// The text of file `path` on the node.
    ///
    /// # Errors
    ///
    /// When the call fails, or the file is missing or too large.
    pub async fn read_file(&self, path: &str) -> CloudResult<String> {
        let text: FileText = self
            .read(
                "read file",
                self.http
                    .get(format!("{}/api/read-file", self.base))
                    .query(&[("path", path)]),
            )
            .await?;
        Ok(text.content)
    }

    /// The agent's work as a patch.
    ///
    /// # Errors
    ///
    /// When the call fails.
    pub async fn patch(&self) -> CloudResult<WorkspacePatch> {
        self.read(
            "patch",
            self.http
                .get(format!("{}/v1/workspace/patch", self.base))
                .timeout(Duration::from_secs(120)),
        )
        .await
    }

    /// Hand one message to an agent on the node.
    ///
    /// # Errors
    ///
    /// When the call fails.
    pub async fn mail(&self, mail: &MeshMail) -> CloudResult<serde_json::Value> {
        self.read(
            "mail",
            self.http
                .post(format!("{}/v1/mesh/mail", self.base))
                .json(mail),
        )
        .await
    }

    /// What the node has under way, by its own count: every turn of a
    /// hosted agent and every agent spawned there, whoever started it.
    /// `None` from a node before `/v1/cloud/processes`.
    ///
    /// # Errors
    ///
    /// When the node can't be asked or answers something else.
    pub async fn processes(
        &self,
    ) -> CloudResult<Option<Vec<aura_core_protocol::cloud::MeshProcess>>> {
        let response = self
            .http
            .get(format!("{}/v1/cloud/processes", self.base))
            .bearer_auth(self.token.current().expose())
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(|err| self.fail("processes", ErrorChain(&err)))?;
        let status = response.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(self.fail("processes", status));
        }
        let rows = response
            .json()
            .await
            .map_err(|err| self.fail("processes", ErrorChain(&err)))?;
        Ok(Some(rows))
    }

    /// Whether chat run `run_id` is still on the node: `false` once it
    /// stopped and was let go, its turn over.
    ///
    /// # Errors
    ///
    /// When the node can't be asked.
    pub async fn run_alive(&self, run_id: &str) -> CloudResult<bool> {
        let response = self
            .http
            .get(format!("{}/v1/run/{run_id}/status", self.base))
            .bearer_auth(self.token.current().expose())
            .send()
            .await
            .map_err(|err| self.fail("run status", ErrorChain(&err)))?;
        let status = response.status();
        let body: serde_json::Value = response
            .json()
            .await
            .map_err(|err| self.fail("run status", ErrorChain(&err)))?;
        if status.is_success() {
            return match body.get("status").and_then(serde_json::Value::as_str) {
                Some("chat_active") => Ok(true),
                _ => Err(self.fail("run status", "unknown chat status")),
            };
        }
        // Only the node's own missing-run responses establish absence.
        // A proxy error or an unclaimed machine tells us nothing.
        let error = body.get("error").and_then(serde_json::Value::as_str);
        if (status == reqwest::StatusCode::NOT_FOUND
            && error == Some(format!("run {run_id} not found").as_str()))
            || (status == reqwest::StatusCode::SERVICE_UNAVAILABLE
                && error == Some("automaton controller unavailable"))
        {
            return Ok(false);
        }
        Err(self.fail("run status", status))
    }

    /// Stop run `run_id` and the turn it has under way.
    ///
    /// # Errors
    ///
    /// When the call fails.
    pub async fn stop_run(&self, run_id: &str) -> CloudResult<()> {
        self.read::<serde_json::Value>(
            "stop run",
            self.http
                .post(format!("{}/v1/run/{run_id}/stop", self.base)),
        )
        .await
        .map(|_| ())
    }

    /// Start a run on the node (`POST /v1/run`): its JSON answer
    /// (`run_id`, `event_stream_url`), or [`RunStart::Busy`] when the
    /// node turns it away because the agent has a turn under way in
    /// another run.
    ///
    /// # Errors
    ///
    /// When the node can't be asked or refuses the run otherwise.
    pub async fn start_run(
        &self,
        request: &aura_core_protocol::RuntimeRequest,
    ) -> CloudResult<RunStart> {
        let post = self
            .http
            .post(format!("{}/v1/run", self.base))
            .json(request)
            .bearer_auth(self.token.current().expose());
        let response = self.send_through("run", post).await?;
        let status = response.status();
        if status.is_success() {
            let started = response
                .json()
                .await
                .map_err(|err| self.fail("run", ErrorChain(&err)))?;
            return Ok(RunStart::Started(started));
        }
        let body = response.text().await.unwrap_or_default();
        let answer: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
        if status == reqwest::StatusCode::CONFLICT && answer["code"] == "agent_busy" {
            let run = answer["run_id"].as_str().unwrap_or_default().to_string();
            return Ok(RunStart::Busy(run));
        }
        Err(self.fail("run", failure_text(&self.node, status, &body)))
    }
}

/// How a node took a run asked for ([`NodeClient::start_run`]).
#[derive(Debug, Clone, PartialEq)]
pub enum RunStart {
    /// Started: its JSON answer (`run_id`, `event_stream_url`).
    Started(serde_json::Value),
    /// Turned away: the agent has a turn under way in this run.
    Busy(String),
}

mod asset;
mod branch_bundle;
pub use branch_bundle::{BranchBundle, NO_BUNDLE_ROUTE};
mod file_part;
mod health;
mod over_exec;
mod queue;
mod read;
mod relay;
mod unreachable;
mod upload_part;
pub use health::NodeHealth;
pub(crate) use unreachable::failure_text;
pub use unreachable::{is_unreachable, READY_TIMEOUT};
