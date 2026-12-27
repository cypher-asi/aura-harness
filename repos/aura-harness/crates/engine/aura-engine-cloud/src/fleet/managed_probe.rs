//! Verify that the provisioned node can do work before publishing the claim.
//! A successful HTTP status alone is not evidence of a completed task.

use std::time::Duration;

use aura_config::BoxdToken;
use serde::de::DeserializeOwned;

use crate::provider::MachineInfo;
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
const RUN_LIMIT: Duration = Duration::from_secs(60);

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

/// The machine comes from a validated fresh bootstrap receipt. Disable scheduled
/// firing, then trigger a single run explicitly. Failed or cancelled probes leave
/// the fresh slot unpublished and subject to the caller's teardown guard.
pub(super) async fn verify(
    machine: &MachineInfo,
    base: &str,
    token: &BoxdToken,
    model: Option<&str>,
    gateway: Option<&BoxdToken>,
) -> CloudResult<()> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| failure(machine, "could not build node client"))?;
    let url = format!("{}/v1/processes", base.trim_end_matches('/'));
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
    let execution = tokio::time::timeout(
        RUN_LIMIT,
        execute(machine, token, &client, &url, id, gateway),
    )
    .await
    .unwrap_or_else(|_| Err(failure(machine, "disposable task timed out after 60s")));
    let cleanup = remove(machine, token, &client, &url).await;
    if let (Err(_), Err(error)) = (&execution, &cleanup) {
        tracing::warn!(%error, "readiness task cleanup also failed; discarding slot");
    }
    execution.and(cleanup)
}

async fn remove(
    machine: &MachineInfo,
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
    machine: &MachineInfo,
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
                return Err(failure(machine, run_failure(run.error.as_deref())))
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

/// What the task failed with when the model refused it for a usage limit.
const LIMIT_REACHED: &str = "disposable task failed: model usage limit reached";

/// Whether `error` is the readiness task refused for a usage limit of the
/// plan account its machine was given.
pub(super) fn met_plan_limit(error: &CloudError) -> bool {
    matches!(error, CloudError::Node { op: OP, message, .. } if message == LIMIT_REACHED)
}

/// What the readiness task is called in its failures.
const OP: &str = "managed readiness task";

// The node stores terminal error frames as "code: message". Neither the
// provider's message nor an unrecognized code is safe to display or log.
fn run_failure(error: Option<&str>) -> &'static str {
    use aura_agent::{ERROR_INSUFFICIENT_CREDITS, ERROR_LIMIT_REACHED, ERROR_UNAUTHORIZED};

    let code = error
        .and_then(|text| text.split_once(": "))
        .map(|(code, _)| code);
    match code {
        Some(ERROR_UNAUTHORIZED) => "disposable task failed: model access denied",
        Some(ERROR_INSUFFICIENT_CREDITS) => "disposable task failed: insufficient model credits",
        Some(ERROR_LIMIT_REACHED) => LIMIT_REACHED,
        Some("rate_limit") => "disposable task failed: model rate limit reached",
        Some("missing_model") => "disposable task failed: no model selected",
        Some("llm_error") => "disposable task failed: model call failed",
        Some("output_limit") => "disposable task failed: model output limit reached",
        Some("disk_full") => "disposable task failed: insufficient disk space on the node",
        Some("kernel_error") => "disposable task failed: node kernel error",
        Some("turn_error") => "disposable task failed: node could not process the turn",
        Some("internal_error") => "disposable task failed: internal node error",
        _ => "disposable task failed",
    }
}

fn failure(machine: &MachineInfo, message: impl Into<String>) -> CloudError {
    CloudError::Node {
        node: machine.name.clone(),
        op: OP,
        message: message.into(),
    }
}

/// Never put a response body or a credential-bearing request into an error.
async fn reply<T: DeserializeOwned>(
    machine: &MachineInfo,
    operation: &'static str,
    request: reqwest::RequestBuilder,
    token: &BoxdToken,
) -> CloudResult<T> {
    tracing::info!(
        operation,
        limit_s = CALL_LIMIT.as_secs(),
        "managed readiness request"
    );
    let fail = |why: &str| failure(machine, format!("{operation}: {why}"));
    let transport = |error: reqwest::Error| {
        if error.is_timeout() {
            fail("node request timed out after 10s; check connectivity")
        } else {
            fail("node request failed; check connectivity")
        }
    };
    let request = request.bearer_auth(token.expose()).timeout(CALL_LIMIT);
    let response = match crate::managed::send(request).await {
        Ok(response) => response,
        Err(error) => return Err(fail(&super::node_reach::describe(&error).await)),
    };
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
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_disabled_task_created_for_this_probe_matches() -> Result<(), serde_json::Error> {
        let mut response: ProcessReply = serde_json::from_value(json!({
            "ok": true, "process": {
                "id": "3768c5de-aa2e-4175-8168-60e801f8c684", "name": "readiness-a",
                "enabled": false, "prompt": PROMPT
            }
        }))?;
        assert!(response.matches("readiness-a", None));
        assert!(!response.matches("readiness-b", None));
        assert!(!response.matches("readiness-a", Some("chatgpt/gpt-5")));
        response.process.config = Some(json!({"model":"chatgpt/gpt-5"}));
        assert!(response.matches("readiness-a", Some("chatgpt/gpt-5")));
        assert!(!response.matches("readiness-a", Some("gpt-5")));
        response.process.enabled = true;
        assert!(!response.matches("readiness-a", None));
        response.process.enabled = false;
        response.ok = false;
        assert!(!response.matches("readiness-a", None));
        Ok(())
    }

    #[test]
    fn only_the_triggered_run_can_supply_status_or_error() -> Result<(), serde_json::Error> {
        use aura_store_db::ProcessRunStatus::Running;
        let process = uuid::Uuid::new_v4();
        let run = uuid::Uuid::new_v4();
        let unrelated = uuid::Uuid::new_v4();
        let mut page: History = serde_json::from_value(json!({
            "ok": true,
            "runs": [
                {"process_id":process, "run_id":unrelated, "status":"success"},
                {"process_id":unrelated, "run_id":run, "status":"success"},
                {"process_id":process, "run_id":unrelated, "status":"failure",
                 "error":"unauthorized: PRIVATE"},
                {"process_id":unrelated, "run_id":run, "status":"failure",
                 "error":"limit_reached: PRIVATE"}
            ]
        }))?;
        assert!(page.matching_run(process, run).is_none());
        page.runs.push(Run {
            process_id: process,
            run_id: run,
            status: Running,
            error: None,
        });
        let matched = page.matching_run(process, run);
        assert_eq!(matched.map(|record| record.status), Some(Running));
        assert!(matched.is_some_and(|record| record.error.is_none()));
        page.ok = false;
        assert!(page.matching_run(process, run).is_none());
        Ok(())
    }

    #[test]
    fn terminal_codes_only_report_fixed_messages() {
        for (code, reason) in [
            ("unauthorized", "model access denied"),
            ("insufficient_credits", "insufficient model credits"),
            ("limit_reached", "model usage limit reached"),
            ("rate_limit", "model rate limit reached"),
            ("missing_model", "no model selected"),
            ("llm_error", "model call failed"),
            ("output_limit", "model output limit reached"),
            ("disk_full", "insufficient disk space on the node"),
            ("kernel_error", "node kernel error"),
            ("turn_error", "node could not process the turn"),
            ("internal_error", "internal node error"),
        ] {
            let raw = format!("{code}: PRIVATE Bearer fleet-token\nunauthorized: other");
            assert_eq!(
                run_failure(Some(&raw)),
                format!("disposable task failed: {reason}")
            );
        }
    }

    #[test]
    fn absent_unknown_or_malformed_errors_do_not_suggest_a_cause() {
        for error in [
            None,
            Some(""),
            Some("PRIVATE Bearer fleet-token: unauthorized: details"),
            Some("unauthorized_extra: PRIVATE"),
            Some("unauthorized:PRIVATE"),
            Some("unauthorized"),
            Some("401: PRIVATE"),
            Some("run ended before completing a turn"),
        ] {
            assert_eq!(run_failure(error), "disposable task failed");
        }
    }

    #[test]
    fn generic_health_replies_and_non_uuid_resource_paths_are_not_task_receipts() {
        for value in [
            json!({"ok":true}),
            json!({"ok":true,"process":{
                "id":"../another-task", "enabled":false, "prompt":PROMPT, "name":"readiness-a"
            }}),
        ] {
            assert!(serde_json::from_value::<ProcessReply>(value).is_err());
        }
    }
}
