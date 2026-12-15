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
}

#[derive(serde::Deserialize)]
struct ProcessReply {
    ok: bool,
    process: Process,
}

impl ProcessReply {
    fn matches(&self, name: &str) -> bool {
        self.ok
            && !self.process.enabled
            && self.process.name == name
            && self.process.prompt == PROMPT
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
) -> CloudResult<()> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| failure(machine, "could not build node client"))?;
    let url = format!("{}/v1/processes", base.trim_end_matches('/'));
    let name = format!("readiness-{}", uuid::Uuid::new_v4());
    let create = client.post(&url).json(&serde_json::json!({
        "name": name, "prompt": PROMPT, "cron": "0 0 1 1 *", "enabled": false
    }));
    let created: ProcessReply = reply(machine, "create", create, token).await?;
    if !created.matches(&name) {
        // Don't delete an unrelated record returned by a stale or broken node.
        return Err(failure(machine, "node did not create the disposable task"));
    }
    let id = created.process.id;
    let url = format!("{url}/{id}");
    let execution = tokio::time::timeout(RUN_LIMIT, execute(machine, token, &client, &url, id))
        .await
        .unwrap_or_else(|_| {
            Err(failure(
                machine,
                "disposable task timed out after 60s; check model access",
            ))
        });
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
) -> CloudResult<()> {
    use aura_store_db::ProcessRunStatus;

    let trigger = client.post(format!("{url}/trigger"));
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
        let status = page
            .status(id, started.run.run_id)
            .ok_or_else(|| failure(machine, "disposable task run not found"))?;
        match status {
            ProcessRunStatus::Success => return Ok(()),
            ProcessRunStatus::Failure => {
                return Err(failure(
                    machine,
                    "disposable task failed; check model access on the managed node",
                ))
            }
            ProcessRunStatus::Running => tokio::time::sleep(Duration::from_secs(1)).await,
        }
    }
}

impl History {
    fn status(
        &self,
        process: uuid::Uuid,
        run: uuid::Uuid,
    ) -> Option<aura_store_db::ProcessRunStatus> {
        if !self.ok {
            return None;
        }
        self.runs
            .iter()
            .find(|record| record.process_id == process && record.run_id == run)
            .map(|record| record.status)
    }
}

fn failure(machine: &MachineInfo, message: impl Into<String>) -> CloudError {
    CloudError::Node {
        node: machine.name.clone(),
        op: "managed readiness task",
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
    let mut response = request
        .bearer_auth(token.expose())
        .timeout(CALL_LIMIT)
        .send()
        .await
        .map_err(transport)?;
    if !response.status().is_success() {
        return Err(fail(&format!(
            "node returned HTTP {}; check managed node access",
            response.status()
        )));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(transport)? {
        if chunk.len() > REPLY_LIMIT - bytes.len() {
            return Err(fail("reply too large"));
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| fail("invalid task reply"))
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
        assert!(response.matches("readiness-a"));
        assert!(!response.matches("readiness-b"));
        response.process.enabled = true;
        assert!(!response.matches("readiness-a"));
        response.process.enabled = false;
        response.ok = false;
        assert!(!response.matches("readiness-a"));
        Ok(())
    }

    #[test]
    fn a_success_from_a_different_run_or_process_does_not_prove_readiness() {
        use aura_store_db::ProcessRunStatus::{Running, Success};
        let process = uuid::Uuid::new_v4();
        let run = uuid::Uuid::new_v4();
        let unrelated = uuid::Uuid::new_v4();
        let mut page = History {
            ok: true,
            runs: vec![
                Run {
                    process_id: process,
                    run_id: unrelated,
                    status: Success,
                },
                Run {
                    process_id: unrelated,
                    run_id: run,
                    status: Success,
                },
            ],
        };
        assert_eq!(page.status(process, run), None);
        page.runs.push(Run {
            process_id: process,
            run_id: run,
            status: Running,
        });
        assert_eq!(page.status(process, run), Some(Running));
        page.ok = false;
        assert_eq!(page.status(process, run), None);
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
