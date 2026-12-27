//! The fleet alone selects the installed runner. Keep its entire attestation
//! fixed across calls, including the process within the selected instance.
use super::{CloudError, CloudResult, ManagedProvider};
use crate::queue_runner::runner_name;
use aura_core_auth::Owner;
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
use uuid::Uuid;

mod api;
mod refusal;

const OP: &str = "managed queue runner";
const REFRESH: Duration = Duration::from_secs(30 * 60);
// The fleet relays up to 4 MiB of node output and adds the caller fields.
const MAX_REPLY: usize = 4 * 1024 * 1024 + 4096;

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
    #[serde(rename = "identity_id", deserialize_with = "receipt_owner")]
    owner: Owner,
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

fn receipt_owner<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Owner, D::Error> {
    Owner::from_subject(&String::deserialize(de)?)
        .ok_or_else(|| serde::de::Error::custom("missing runner owner"))
}

impl ManagedProvider {
    pub(crate) fn queue_caller(&self) -> CloudResult<Owner> {
        match self.owner() {
            Owner::Local => Err(refused()),
            owner => Ok(owner),
        }
    }

    async fn queue_call(
        &self,
        caller: &Owner,
        request: &Request<'_>,
    ) -> CloudResult<(Reply, Uuid)> {
        if &self.queue_caller()? != caller {
            return Err(refused());
        }
        let endpoint = match &self.grant {
            Some(grant)
                if matches!(
                    request.action,
                    Action::Probe | Action::Page { .. } | Action::Entries(_) | Action::Log(_)
                ) =>
            {
                format!("{}/v1/hub/cloud/runner", grant.origin())
            }
            Some(_) => return Err(refused()),
            None => format!("{}/runner/managed", self.endpoint),
        };
        let post = self.agent_request(reqwest::Method::POST, endpoint).await?;
        if &self.queue_caller()? != caller {
            return Err(refused());
        }
        let trace = Uuid::new_v4();
        let response = super::send(post
            .header("x-aura-runner-trace", trace.simple().to_string())
            .json(request))
            .await
            .map_err(|_| refusal::failure(trace, request.action.operation(), None, "Could not reach Aura API. Check connectivity and queue ownership before another switch."))?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(self
                .candidate_refusal(response, trace, request.action.operation())
                .await);
        }
        let invalid = |reason| request.action.invalid_receipt(trace, reason);
        let reply: Reply = self
            .read_json(OP, response, MAX_REPLY)
            .await
            .map_err(|_| invalid("The runner sent an incomplete or unreadable reply."))?;
        if self.queue_caller().as_ref().ok() != Some(caller) || &reply.pins.owner != caller {
            return Err(invalid(
                "The runner account does not match the signed-in account.",
            ));
        }
        Ok((reply, trace))
    }
}

impl Action<'_> {
    fn operation(&self) -> &'static str {
        match self {
            Self::Prepare => "prepare",
            Self::Probe => "probe",
            Self::Stage { .. } => "stage",
            Self::Refresh => "refresh",
            Self::Page { .. } => "page",
            Self::Entries(_) => "entries",
            Self::Act(_) => "act",
            Self::Log(_) => "log",
            Self::Drain(_) => "drain",
            Self::ReleaseIfDrained => "release-if-drained",
        }
    }

    fn invalid_reply(&self, trace: Uuid) -> CloudError {
        if matches!(self, Self::Stage { .. }) {
            refusal::invalid_stage(trace)
        } else {
            refusal::invalid(trace, self.operation())
        }
    }

    fn invalid_receipt(&self, trace: Uuid, reason: &'static str) -> CloudError {
        if matches!(self, Self::Probe) {
            refusal::failure(trace, "probe", Some(200), reason)
        } else {
            self.invalid_reply(trace)
        }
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

impl Reply {
    fn verified_pins(
        self,
        request: &Request<'_>,
        lease: Option<&LeaseRecord>,
        trace: Uuid,
    ) -> CloudResult<Pins> {
        let Self {
            pins,
            lease: observed,
            result,
        } = self;
        let invalid = |reason| request.action.invalid_receipt(trace, reason);
        if !pins.valid_for(request.repository, request.repository_id, request.target) {
            return Err(invalid(
                "The runner identity, repository or branch did not match.",
            ));
        }
        if let Some(before) = lease {
            // Probe already returns page(0) from the installed process. A
            // renewal may extend this lease between the two observations.
            let now = observed.ok_or_else(|| invalid("The runner has no active lease."))?;
            if !pins.live(before, before.epoch) || !pins.live(&now, before.epoch) {
                return Err(invalid(
                    "The Git lease expired or the runner owner or epoch changed.",
                ));
            }
            if now.expires_at < before.expires_at {
                return Err(invalid("The runner reported an older lease than Git."));
            }
            let page = pins.page(result).map_err(|_| {
                invalid("The queue page is invalid or belongs to another runner or repository.")
            })?;
            if page.drained {
                return Err(invalid(
                    "The cloud runner is drained and cannot accept work.",
                ));
            }
        } else if observed.is_some() || !result.is_null() {
            return Err(request.action.invalid_reply(trace));
        }
        Ok(pins)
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
        caller: &Owner,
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
        let (reply, trace) = provider.queue_call(caller, &request).await?;
        let pins = reply.verified_pins(&request, lease, trace)?;
        Ok(Self {
            name: pins.name.clone(),
            provider: Arc::clone(provider),
            pins,
            epoch: lease.map(|record| record.epoch),
            refresh_at: Mutex::new(Instant::now() + REFRESH),
        })
    }

    async fn pinned(&self, action: Action<'_>, epoch: u64) -> CloudResult<(Value, Uuid)> {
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
        let (reply, trace) = self.provider.queue_call(&self.pins.owner, &request).await?;
        let valid_lease = match &reply.lease {
            None => unleased,
            Some(record) => !unleased && self.pins.live(record, epoch),
        };
        if reply.pins != self.pins || !valid_lease {
            return Err(request.action.invalid_reply(trace));
        }
        Ok((reply.result, trace))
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
        let (result, trace) = self.pinned(action, local.epoch).await?;
        let page = self
            .pins
            .page(result)
            .map_err(|_| refusal::invalid_stage(trace))?;
        if !acknowledges(&page, journal) {
            return Err(refusal::invalid_stage(trace));
        }
        if local.expires_at <= Utc::now() {
            return Err(refusal::failure(trace, "stage", Some(200), "The local lease expired during staging. Verify the current Git queue owner before another switch."));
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
