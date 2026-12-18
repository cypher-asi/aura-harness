//! The disposable model task the first-turn check runs on a node: a
//! disabled process with a fixed prompt, triggered once, its run polled
//! until it ends, then removed. A successful HTTP status alone is not
//! evidence of a completed model turn.
//!
//! # Failure modes
//!
//! A run that fails for a model reason (the node's terminal error code) or
//! does not end within its limit is `MODEL_ACCESS` with the reason only;
//! the provider's text is never shown or logged. Anything else the node
//! does is a [`CloudError::Node`] with a fixed message. A cleanup that
//! fails after the run is only logged: the model answered.

use std::time::Duration;

use aura_config::BoxdToken;
use aura_launch::wire::messages::{self, ModelAccessReason};
use serde::de::DeserializeOwned;

use crate::hub::node_client::NodeClient;
use crate::{CloudError, CloudResult};

const CALL_LIMIT: Duration = Duration::from_secs(10);
const REPLY_LIMIT: usize = 4096;

#[derive(serde::Deserialize)]
struct Process {
    id: uuid::Uuid,
    name: String,
    prompt: String,
    enabled: bool,
    config: Option<serde_json::Value>,
}

#[derive(serde::Deserialize)]
struct ProcessReply {
    ok: bool,
    process: Process,
}

impl ProcessReply {
    fn matches(&self, name: &str, model: Option<&str>) -> bool {
        self.ok
            && !self.process.enabled
            && self.process.name == name
            && self.process.prompt == PROMPT
            && model.is_none_or(|id| {
                self.process
                    .config
                    .as_ref()
                    .and_then(|c| c["model"].as_str())
                    == Some(id)
            })
    }
}

#[derive(serde::Deserialize)]
struct Deleted {
    ok: bool,
}

const PROMPT: &str = "Reply with READY only. Do not use tools or change anything.";
/// Longest the disposable task may take, from its trigger to its end.
pub(super) const RUN_LIMIT: Duration = Duration::from_secs(60);

#[derive(serde::Deserialize)]
struct Run {
    process_id: uuid::Uuid,
    run_id: uuid::Uuid,
    status: aura_store_db::ProcessRunStatus,
    error: Option<String>,
}

#[derive(serde::Deserialize)]
struct Triggered {
    ok: bool,
    run: Run,
}

#[derive(serde::Deserialize)]
struct History {
    ok: bool,
    runs: Vec<Run>,
}

/// Run the disposable task on `node` with `model` and, for a Gateway
/// model, its `gateway` grant, within `limit`. Scheduled firing is
/// disabled; the run is triggered once, explicitly.
///
/// # Errors
/// `MODEL_ACCESS` ([`CloudError::Launch`]) for a model failure or a run
/// past `limit`; [`CloudError::Node`] for anything else the node does.
pub(super) async fn verify(
    node: &NodeClient,
    model: Option<&str>,
    gateway: Option<&BoxdToken>,
    limit: Duration,
) -> CloudResult<()> {
    let (machine, token) = (node.node(), &node.token());
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| failure(machine, "could not build node client"))?;
    let url = format!("{}/v1/processes", node.base().trim_end_matches('/'));
    let name = format!("readiness-{}", uuid::Uuid::new_v4());
    let mut task = serde_json::json!({
        "name": name, "prompt": PROMPT, "cron": "0 0 1 1 *", "enabled": false
    });
    if let Some(id) = model {
        task["config"] = serde_json::json!({"model":id});
    }
    let create = client.post(&url).json(&task);
    let created: ProcessReply = reply(machine, "create", create, token).await?;
    if !created.matches(&name, model) {
        // Don't delete an unrelated record returned by a stale or broken node.
        return Err(failure(machine, "node did not create the disposable task"));
    }
    let id = created.process.id;
    let url = format!("{url}/{id}");
    let execution =
        tokio::time::timeout(limit, execute(machine, token, &client, &url, id, gateway))
            .await
            .unwrap_or_else(|_| Err(model_failed(ModelAccessReason::TimedOut)));
    if let Err(error) = remove(machine, token, &client, &url).await {
        tracing::warn!(%error, "the first-turn check could not remove its disposable task");
    }
    execution
}

async fn remove(
    machine: &str,
    token: &BoxdToken,
    client: &reqwest::Client,
    url: &str,
) -> CloudResult<()> {
    let removed: Deleted = reply(machine, "delete", client.delete(url), token).await?;
    if !removed.ok {
        return Err(failure(machine, "node did not remove the disposable task"));
    }
    Ok(())
}

async fn execute(
    machine: &str,
    token: &BoxdToken,
    client: &reqwest::Client,
    url: &str,
    id: uuid::Uuid,
    gateway: Option<&BoxdToken>,
) -> CloudResult<()> {
    use aura_store_db::ProcessRunStatus;

    let mut trigger = client.post(format!("{url}/trigger"));
    if let Some(grant) = gateway {
        let mut header = reqwest::header::HeaderValue::from_str(grant.expose())
            .map_err(|_| failure(machine, "invalid Gateway authorization"))?;
        header.set_sensitive(true);
        trigger = trigger.header("x-aura-gateway-token", header);
    }
    let started: Triggered = reply(machine, "trigger", trigger, token).await?;
    if !started.ok
        || started.run.process_id != id
        || started.run.status != ProcessRunStatus::Running
    {
        return Err(failure(machine, "node did not start the disposable task"));
    }
    let history = format!("{url}/runs");
    loop {
        let page: History = reply(machine, "poll", client.get(&history), token).await?;
        let run = page
            .matching_run(id, started.run.run_id)
            .ok_or_else(|| failure(machine, "disposable task run not found"))?;
        match run.status {
            ProcessRunStatus::Success => return Ok(()),
            ProcessRunStatus::Failure => {
                return Err(match run_failure(run.error.as_deref()) {
                    RunFailure::Model(reason) => model_failed(reason),
                    RunFailure::Node(why) => failure(machine, why),
                })
            }
            ProcessRunStatus::Running => tokio::time::sleep(Duration::from_secs(1)).await,
        }
    }
}

impl History {
    fn matching_run(&self, process: uuid::Uuid, run: uuid::Uuid) -> Option<&Run> {
        if !self.ok {
            return None;
        }
        self.runs
            .iter()
            .find(|record| record.process_id == process && record.run_id == run)
    }
}

/// Why the disposable task's run failed: the model, or the node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunFailure {
    Model(ModelAccessReason),
    Node(&'static str),
}

// The node stores terminal error frames as "code: message". Neither the
// provider's message nor an unrecognized code is safe to display or log.
fn run_failure(error: Option<&str>) -> RunFailure {
    use aura_agent::{ERROR_INSUFFICIENT_CREDITS, ERROR_LIMIT_REACHED, ERROR_UNAUTHORIZED};
    use ModelAccessReason as Reason;
    use RunFailure::{Model, Node};

    let code = error
        .and_then(|text| text.split_once(": "))
        .map(|(code, _)| code);
    match code {
        Some(ERROR_UNAUTHORIZED) => Model(Reason::Denied),
        Some(ERROR_INSUFFICIENT_CREDITS) => Model(Reason::NoCredits),
        Some(ERROR_LIMIT_REACHED) => Model(Reason::UsageLimit),
        Some("rate_limit") => Model(Reason::RateLimit),
        Some("missing_model") => Model(Reason::NoModel),
        Some("llm_error") => Model(Reason::CallFailed),
        Some("output_limit") => Model(Reason::OutputLimit),
        Some("disk_full") => Node("disposable task failed: insufficient disk space on the node"),
        Some("kernel_error") => Node("disposable task failed: node kernel error"),
        Some("turn_error") => Node("disposable task failed: node could not process the turn"),
        Some("internal_error") => Node("disposable task failed: internal node error"),
        _ => Node("disposable task failed"),
    }
}

fn model_failed(reason: ModelAccessReason) -> CloudError {
    CloudError::Launch(Box::new(messages::model_access_failed(reason)))
}

fn failure(machine: &str, message: impl Into<String>) -> CloudError {
    CloudError::Node {
        node: machine.to_owned(),
        op: "first-turn model check",
        message: message.into(),
    }
}

/// Never put a response body or a credential-bearing request into an error.
async fn reply<T: DeserializeOwned>(
    machine: &str,
    operation: &'static str,
    request: reqwest::RequestBuilder,
    token: &BoxdToken,
) -> CloudResult<T> {
    tracing::info!(
        operation,
        limit_s = CALL_LIMIT.as_secs(),
        "first-turn model check request"
    );
    let fail = |why: &str| failure(machine, format!("{operation}: {why}"));
    let transport = |error: reqwest::Error| {
        if error.is_timeout() {
            fail("node request timed out after 10s; check connectivity")
        } else {
            fail("node request failed; check connectivity")
        }
    };
    let response = request
        .bearer_auth(token.expose())
        .timeout(CALL_LIMIT)
        .send()
        .await
        .map_err(transport)?;
    let status = response.status();
    if operation == "create" && status == reqwest::StatusCode::SERVICE_UNAVAILABLE {
        // Keep the HTTP failure even if the optional evidence is unreadable.
        let body = bounded_body(response).await.ok().flatten();
        let hint = unavailable_hint(body.as_deref());
        return Err(fail(&format!("HTTP {status}; {hint}")));
    }
    if !status.is_success() {
        return Err(fail(&format!(
            "node returned HTTP {status}; check managed node access"
        )));
    }
    let bytes = bounded_body(response)
        .await
        .map_err(transport)?
        .ok_or_else(|| fail("reply too large"))?;
    serde_json::from_slice(&bytes).map_err(|_| fail("invalid task reply"))
}

async fn bounded_body(mut response: reqwest::Response) -> reqwest::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if chunk.len() > REPLY_LIMIT - bytes.len() {
            return Ok(None);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Some(bytes))
}

// A proxy can mimic either node response. Describe signatures, not provenance.
fn unavailable_hint(body: Option<&[u8]>) -> &'static str {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct StoreError<'a> {
        ok: bool,
        error: &'a str,
    }
    match body {
        Some([]) => "empty reply; check node claim and proxy routing",
        Some(bytes)
            if bytes.trim_ascii_start().starts_with(b"{")
                && matches!(
                    serde_json::from_slice(bytes),
                    Ok(StoreError {
                        ok: false,
                        error: "process store unavailable"
                    })
                ) =>
        {
            "reply matches unavailable process store"
        }
        _ => "unknown reply; check managed node and proxy",
    }
}

#[cfg(test)]
mod tests;
