//! The fleet alone selects the installed runner. Keep its entire attestation
//! fixed across calls, including the process within the selected instance.
use super::{CloudError, CloudResult, ManagedProvider};
use crate::queue_runner::runner_name;
use aura_exec_merge_queue::lease::LeaseRecord;
use aura_exec_merge_queue::runner::{ActRequest, DrainRequest, EnqueueRequest, RunnerPage};
use aura_exec_merge_queue::{LogQuery, MergeEntry, Paused, QueueState};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;
use tokio::time::Instant;

mod api;

const OP: &str = "managed queue runner";
const REFRESH: Duration = Duration::from_secs(30 * 60);
// The fleet relays up to 4 MiB of node output and adds the caller fields.
const MAX_REPLY: usize = 4 * 1024 * 1024 + 4096;

/// Runner errors never display server text, even a launch-shaped error.
pub(super) fn denial(action: &'static str, code: Option<&str>) -> CloudError {
    let reason = match code {
        Some("RUNNER_GRANT_MISSING") => "Check the GitHub link and ask an operator to enable a runner grant for this account.",
        Some("RUNNER_GRANT_CONFLICT") => "Ask an operator to align this account’s enabled grants on one approved release.",
        Some("RUNNER_RELEASE_UNAVAILABLE") => "Ask an operator to check the approved runner channel, receipt and snapshot.",
        Some("RUNNER_POOL_UNAVAILABLE") => "Ask an operator to configure the managed runner pool.",
        _ => "Check GitHub App access and ask an operator to verify runner enrollment for this repository and target.",
    };
    CloudError::RunnerRefused { action, reason }
}

pub(crate) fn refused() -> CloudError {
    CloudError::InvalidResponse {
        op: OP,
        message: "could not verify the managed runner, its queue or its lease".into(),
    }
}

#[derive(Serialize)]
struct Request<'a> {
    repository: &'a str,
    repository_id: u64,
    target: &'a str,
    #[serde(flatten)]
    action: Action<'a>,
    #[serde(flatten)]
    fence: Option<Fence<'a>>,
}

#[derive(Serialize)]
struct Fence<'a> {
    instance_id: &'a str,
    process_id: &'a str,
    epoch: u64,
}

#[derive(Serialize)]
#[serde(tag = "action", content = "body", rename_all = "kebab-case")]
enum Action<'a> {
    Prepare,
    Probe,
    Stage {
        owner: &'a str,
        next_seq: u64,
        entries: &'a [MergeEntry],
        paused: Option<&'a Paused>,
    },
    Refresh,
    Page {
        finished: usize,
    },
    Entries(&'a EnqueueRequest),
    Act(&'a ActRequest),
    Log(&'a LogQuery),
    Drain(DrainRequest),
    ReleaseIfDrained,
}

#[derive(Deserialize, PartialEq, Eq)]
struct Pins {
    name: String,
    instance_id: String,
    process_id: String,
    build: String,
    repository: String,
    repository_id: u64,
    target: String,
    identity_id: String,
    tenant_user_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    #[serde(flatten)]
    pins: Pins,
    // Absent is not evidence of a null lease.
    #[serde(deserialize_with = "Option::deserialize")]
    lease: Option<LeaseRecord>,
    result: Value,
}

impl ManagedProvider {
    pub(crate) fn queue_caller(&self) -> CloudResult<String> {
        self.auth
            .identity()
            .zid_account()
            .map(|account| account.identity_id)
            .filter(|id| !id.trim().is_empty())
            .ok_or_else(refused)
    }

    async fn queue_call(&self, caller: &str, request: Request<'_>) -> CloudResult<Reply> {
        if self.queue_caller()? != caller {
            return Err(refused());
        }
        let token = self.zid_token().await?;
        if self.queue_caller()? != caller {
            return Err(refused());
        }
        let response = self
            .client
            .post(format!("{}/runner/managed", self.endpoint))
            .bearer_auth(token.as_str())
            .json(&request)
            .send()
            .await
            .map_err(|err| self.request_error(OP, &err))?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(self.refusal("candidate", response, refused()).await);
        }
        let reply: Reply = self.decode(OP, response, MAX_REPLY).await?;
        if self.queue_caller()? != caller || reply.pins.identity_id != caller {
            return Err(refused());
        }
        Ok(reply)
    }
}

fn lower_hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Pins {
    fn valid_for(&self, repository: &str, id: u64, target: &str) -> bool {
        self.repository == repository
            && self.repository_id == id
            && self.target == target
            && !self.tenant_user_id.trim().is_empty()
            && !self.build.trim().is_empty()
            && !self.instance_id.trim().is_empty()
            && self.instance_id != self.name
            && lower_hex(&self.process_id, 64)
            && self
                .name
                .strip_prefix(&format!("{}-", runner_name(repository)))
                .is_some_and(|tag| lower_hex(tag, 8))
    }

    fn live(&self, lease: &LeaseRecord, epoch: u64) -> bool {
        lease.owner == format!("runner:{}", self.name)
            && epoch != 0
            && lease.epoch == epoch
            && lease.expires_at > Utc::now()
    }

    fn page(&self, result: Value) -> CloudResult<RunnerPage> {
        let page: RunnerPage = serde_json::from_value(result).map_err(|_| refused())?;
        if page.owner != format!("runner:{}", self.name)
            || page.repository_id != Some(self.repository_id)
        {
            return Err(refused());
        }
        Ok(page)
    }
}

/// A managed queue client pinned to one account, installation and process.
/// A newly prepared candidate cannot serve queue calls until staged.
pub struct ManagedCandidate {
    /// The distinct slot whose lease owner is `runner:<name>`.
    pub name: String,
    provider: Arc<ManagedProvider>,
    pins: Pins,
    epoch: Option<u64>,
    refresh_at: Mutex<Instant>,
}

impl ManagedCandidate {
    pub(crate) async fn open(
        provider: &Arc<ManagedProvider>,
        caller: &str,
        repository: &str,
        repository_id: u64,
        target: &str,
        lease: Option<&LeaseRecord>,
    ) -> CloudResult<Self> {
        if repository_id == 0 || target.trim().is_empty() {
            return Err(refused());
        }
        let request = Request {
            repository,
            repository_id,
            target,
            action: if lease.is_some() {
                Action::Probe
            } else {
                Action::Prepare
            },
            fence: None,
        };
        let Reply {
            pins,
            lease: observed,
            result,
        } = provider.queue_call(caller, request).await?;
        if !pins.valid_for(repository, repository_id, target) || observed.as_ref() != lease {
            return Err(refused());
        }
        match lease {
            Some(record) if pins.live(record, record.epoch) => {
                pins.page(result)?;
            }
            None if result.is_null() => {}
            _ => return Err(refused()),
        }
        Ok(Self {
            name: pins.name.clone(),
            provider: Arc::clone(provider),
            pins,
            epoch: lease.map(|record| record.epoch),
            refresh_at: Mutex::new(Instant::now() + REFRESH),
        })
    }

    async fn pinned(&self, action: Action<'_>, epoch: u64) -> CloudResult<Value> {
        if self.name != self.pins.name {
            return Err(refused());
        }
        let unleased = matches!(action, Action::Stage { .. } | Action::ReleaseIfDrained);
        let request = Request {
            repository: &self.pins.repository,
            repository_id: self.pins.repository_id,
            target: &self.pins.target,
            action,
            fence: Some(Fence {
                instance_id: &self.pins.instance_id,
                process_id: &self.pins.process_id,
                epoch,
            }),
        };
        let reply = self
            .provider
            .queue_call(&self.pins.identity_id, request)
            .await?;
        let valid_lease = match &reply.lease {
            None => unleased,
            Some(record) => !unleased && self.pins.live(record, epoch),
        };
        if reply.pins != self.pins || !valid_lease {
            return Err(refused());
        }
        Ok(reply.result)
    }

    /// Stage the local journal without transferring the Git lease. Only a
    /// matching acknowledgement enables calls at the successor epoch.
    ///
    /// # Errors
    /// Refuses an invalid local lease, a second stage or a different queue,
    /// pause, account, instance or process in the acknowledgement.
    pub async fn stage(&mut self, local: &LeaseRecord, journal: &QueueState) -> CloudResult<()> {
        let successor = local.epoch.checked_add(1).ok_or_else(refused)?;
        if self.epoch.is_some()
            || local.epoch == 0
            || local.expires_at <= Utc::now()
            || local
                .owner
                .strip_prefix("hub:")
                .is_none_or(|id| id.trim().is_empty())
        {
            return Err(refused());
        }
        let action = Action::Stage {
            owner: &local.owner,
            next_seq: journal.next_seq,
            entries: &journal.entries,
            paused: journal.paused.as_ref(),
        };
        let page = self.pins.page(self.pinned(action, local.epoch).await?)?;
        if !acknowledges(&page, journal) || local.expires_at <= Utc::now() {
            return Err(refused());
        }
        self.epoch = Some(successor);
        Ok(())
    }
}

fn acknowledges(page: &RunnerPage, journal: &QueueState) -> bool {
    fn key(entry: &MergeEntry) -> (&str, &str, aura_exec_merge_queue::MergeStatus) {
        (&entry.branch, &entry.head, entry.status)
    }
    let waiting = journal
        .entries
        .iter()
        .filter(|entry| !entry.status.is_finished());
    page.paused == journal.paused && waiting.map(key).eq(page.entries.iter().map(key))
}

#[cfg(test)]
mod tests;
