//! Explicit, enrolled transfers. There is no lifecycle authority on the
//! incumbent relay. A candidate has its own permanent name and starts with
//! no lease; only the outgoing owner's Git CAS can make it a writer.
use super::super::cloud_hub::RunnerReason as Reason;
use super::{
    binding, catalog, configured, private, verify, AppState, Caller, CloudHubs, Error, NewHubVm,
    Slots, VmStatus, LABEL_ROLE, ROLE_QUEUE_RUNNER,
};
use crate::github::{flow::plain_branch, GithubLink, GithubService, RepoName};
use aura_hub_client::github::{TokenAccess, TokenAsk};
use axum::{
    body::Bytes,
    extract::State,
    http::{header, HeaderMap, Uri},
    response::Response,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

mod install;
pub(super) mod pool;
mod roster;
#[cfg(test)]
mod tests;

pub(super) const ROLLOUT: &str = "aura.queue-v1";
const RECEIPT: &str = "managed-runner-install-v1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    action: String,
    repository: String,
    repository_id: u64,
    target: String,
    instance_id: Option<String>,
    process_id: Option<String>,
    epoch: Option<u64>,
    #[serde(default)]
    body: Value,
}

impl Request {
    fn validate(&self) -> Result<(), Error> {
        let valid_scope = match self.action.as_str() {
            "prepare" | "probe" => {
                self.instance_id.is_none()
                    && self.process_id.is_none()
                    && self.epoch.is_none()
                    && self.body.is_null()
            }
            "stage" | "refresh" | "page" | "entries" | "act" | "log" | "drain"
            | "release-if-drained" => {
                self.instance_id.as_deref().is_some_and(|id| !id.is_empty())
                    && self.process_id.as_deref().is_some_and(process_id)
                    && self.epoch.is_some_and(|epoch| epoch > 0)
            }
            _ => false,
        };
        if !valid_scope
            || self.repository_id == 0
            || RepoName::parse(&self.repository).is_none()
            || !plain_branch(&self.target)
            || self
                .target
                .split('/')
                .any(|s| s.starts_with('.') || s.ends_with(".lock"))
        {
            return Err(Error::Fleet);
        }
        Ok(())
    }

    fn slot(&self, slots: &Slots, tenant: &str, github_id: u64) -> Result<NewHubVm, Error> {
        let tag =
            blake3::hash(format!("aura-repo:{}", self.repository.to_ascii_lowercase()).as_bytes())
                .to_hex();
        let prefix = format!("aura-queue-{}-", &tag[..8]);
        let selection = format!("{}:{github_id}:{}", self.repository_id, self.target);
        let mut matching = slots
            .iter()
            .filter(|(_, labels)| labels.get(ROLLOUT) == Some(&selection));
        let (name, labels) = matching.next().ok_or(Error::Fleet)?;
        if matching.next().is_some()
            || labels.get(LABEL_ROLE).map(String::as_str) != Some(ROLE_QUEUE_RUNNER)
            || !name.strip_prefix(&prefix).is_some_and(|s| {
                s.len() == 8
                    && s.bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            })
        {
            return Err(Error::Fleet);
        }
        binding(name, labels, tenant)
    }
}

fn process_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

struct Selection<'a> {
    hubs: &'a CloudHubs,
    github: &'a GithubService,
    link: GithubLink,
    identity: &'a str,
    tenant: String,
    slot: NewHubVm,
    reservation: Option<pool::Reservation<'a>>,
    release: super::channel::Version,
    request: Request,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct Receipt {
    exp: u64,
    identity: String,
    tenant: String,
    name: String,
    instance_id: String,
    process_id: String,
    release: String,
    repository: String,
    repository_id: u64,
    target: String,
    github_id: u64,
    linked_at_ms: i64,
}

pub(super) async fn handle(
    State(state): State<AppState>,
    caller: Caller,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, Error> {
    execute(&state, &caller, &uri, &headers, &body)
        .await
        .inspect_err(|error| log_refusal(&headers, error))
}

fn trace(headers: &HeaderMap) -> Option<&str> {
    let mut values = headers.get_all("x-aura-runner-trace").iter();
    let value = values.next()?.to_str().ok()?;
    (values.next().is_none()
        && value.len() == 32
        && value.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f')))
    .then_some(value)
}

fn log_refusal(headers: &HeaderMap, error: &Error) {
    if let Error::Managed(reason) = error {
        tracing::warn!(parent: None, reason = reason.code(), runner_trace = trace(headers), "managed runner refused");
    }
}

async fn execute(
    state: &AppState,
    caller: &Caller,
    uri: &Uri,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<Response, Error> {
    let request: Request =
        serde_json::from_slice(body).map_err(|_| Error::Managed(Reason::Request))?;
    request
        .validate()
        .map_err(|e| Reason::Request.classify(e))?;
    if uri.query().is_some() {
        return Err(Error::Managed(Reason::Request));
    }
    if headers.get_all(header::AUTHORIZATION).iter().count() != 1
        || caller
            .session_id
            .as_deref()
            .is_none_or(|id| id.trim().is_empty())
    {
        return Err(Error::Managed(Reason::Session));
    }
    // A refreshed access token is sufficient for normal traffic. Allocation
    // and ownership changes require a recent interactive sign-in.
    if matches!(
        request.action.as_str(),
        "prepare" | "stage" | "release-if-drained" | "drain"
    ) && !caller.is_fresh()
    {
        return Err(Error::NotFresh);
    }
    let selection = select(state, &caller.user, request).await?;
    let answer = selection.run().await?;
    Ok(private(&answer))
}

// The guest's timer can request rotation while the desktop is off. This
// narrowly scoped receipt grants neither a queue operation nor a token:
// rotation is delivered solely to its original private, enrolled slot.
pub(super) async fn renew(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, Error> {
    renew_guest(&state, &body)
        .await
        .map_err(|e| Reason::Receipt.classify(e))
        .inspect_err(|error| log_refusal(&headers, error))
}

async fn renew_guest(state: &AppState, body: &[u8]) -> Result<Response, Error> {
    if body.len() > 8192 {
        return Err(Error::Fleet);
    }
    let github = state
        .github
        .as_ref()
        .ok_or(Error::Managed(Reason::GithubConfig))?;
    let signed = std::str::from_utf8(body).map_err(|_| Error::Fleet)?;
    let receipt: Receipt = github
        .sealer
        .open(RECEIPT, signed, aura_zauth::unix_now())
        .map_err(|_| Error::Fleet)?;
    let user = crate::auth::ZosUserId::new(&receipt.identity).ok_or(Error::Fleet)?;
    let request = Request {
        action: "probe".into(),
        repository: receipt.repository.clone(),
        repository_id: receipt.repository_id,
        target: receipt.target.clone(),
        instance_id: Some(receipt.instance_id.clone()),
        process_id: Some(receipt.process_id.clone()),
        epoch: None,
        body: Value::Null,
    };
    let selection = select(state, &user, request).await?;
    if receipt != selection.receipt(&receipt.instance_id, &receipt.process_id, receipt.exp) {
        return Err(Error::Fleet);
    }
    // Verify the guest still holds the remote lease before minting.
    selection.run().await?;
    selection.rotate().await?;
    Ok(private(&json!({"renewed":true})))
}

async fn select<'a>(
    state: &'a AppState,
    user: &'a crate::auth::ZosUserId,
    request: Request,
) -> Result<Selection<'a>, Error> {
    let identity = user.as_str();
    let hubs = configured(state)?;
    let github = state
        .github
        .as_deref()
        .ok_or(Error::Managed(Reason::GithubConfig))?;
    let account = state
        .accounts
        .find(user)
        .await?
        .ok_or(Error::Managed(Reason::Account))?;
    let tenant = account.user_id.to_string();
    let link = state
        .github_links
        .get(account)
        .await?
        .ok_or(Error::Managed(Reason::GithubLink))?;
    let (slot, release, reservation) = if hubs.slots.is_some() {
        // Never broaden a static roster after an invalid or missing entry.
        let slots =
            catalog::enrollment(hubs, identity).map_err(|e| Reason::Enrollment.classify(e))?;
        let slot = request
            .slot(&slots, &tenant, link.github_user_id)
            .map_err(|e| Reason::Binding.classify(e))?;
        let (slot, release) = roster::release(state, hubs, slot)
            .await
            .map_err(|e| Reason::Release.classify(e))?;
        (slot, release, None)
    } else {
        pool::candidate(state, hubs, account, &link, &request)
            .await
            .map_err(|e| Reason::Binding.classify(e))?
    };
    Ok(Selection {
        hubs,
        github,
        link,
        identity,
        tenant,
        slot,
        reservation,
        release,
        request,
    })
}

impl Selection<'_> {
    fn receipt(&self, instance_id: &str, process_id: &str, exp: u64) -> Receipt {
        Receipt {
            exp,
            identity: self.identity.into(),
            tenant: self.tenant.clone(),
            name: self.slot.name.clone(),
            instance_id: instance_id.into(),
            process_id: process_id.into(),
            release: self.release.sha256.clone(),
            repository: self.request.repository.clone(),
            repository_id: self.request.repository_id,
            target: self.request.target.clone(),
            github_id: self.link.github_user_id,
            linked_at_ms: self.link.linked_at_ms,
        }
    }

    async fn prepare(&self) -> Result<(), Error> {
        let name = &self.slot.name;
        let boxd = &self.hubs.boxd;
        let exists = boxd
            .get(name)
            .await
            .map_err(|_| Error::Managed(Reason::Instance))?
            .is_some();
        if let Some(grant) = &self.reservation {
            // Never retry an ambiguous creation or adopt an existing VM.
            match (grant.bound(), exists) {
                (true, false) => return Err(Error::Managed(Reason::PartialAllocation)),
                (false, true) => return Err(Error::Managed(Reason::Instance)),
                _ => {}
            }
        }
        if !exists {
            self.install()
                .await
                .map_err(|e| Reason::Startup.classify(e))?;
        }
        Ok(())
    }

    async fn installed(&self) -> Result<Receipt, Error> {
        let req = &self.request;
        let name = &self.slot.name;
        let boxd = &self.hubs.boxd;
        if req.action == "prepare" {
            self.prepare().await?;
        }
        let (vm, id) = boxd
            .runner_instance(name)
            .await
            .map_err(|_| Error::Managed(Reason::Instance))?;
        verify(&vm, &self.slot).map_err(|e| Reason::Instance.classify(e))?;
        if vm.status != VmStatus::Running
            || id.is_empty()
            || id == *name
            || req.instance_id.as_ref().is_some_and(|pin| pin != &id)
        {
            return Err(Error::Managed(Reason::Instance));
        }
        // A name/label match alone never establishes installation. Recheck
        // the signed launch receipt on the immutable provider ID, then make
        // the node compare its own in-memory process pin during dispatch.
        let bytes = self
            .exec(&id, "cat /var/lib/aura/runner.receipt", None, 5)
            .await?;
        let receipt: Receipt = self
            .github
            .sealer
            .open(
                RECEIPT,
                std::str::from_utf8(&bytes).map_err(|_| Error::Fleet)?,
                aura_zauth::unix_now(),
            )
            .map_err(|_| Error::Fleet)?;
        if !process_id(&receipt.process_id)
            || receipt != self.receipt(&id, &receipt.process_id, receipt.exp)
            || req
                .process_id
                .as_ref()
                .is_some_and(|pin| pin != &receipt.process_id)
        {
            return Err(Error::Fleet);
        }
        Ok(receipt)
    }

    async fn run(&self) -> Result<Value, Error> {
        let req = &self.request;
        let receipt = self
            .installed()
            .await
            .map_err(|e| Reason::Receipt.classify(e))?;
        let id = &receipt.instance_id;
        if req.action == "stage" {
            self.exec(id, "for i in $(seq 1 12); do test -d /workspace/queue/repo/.git && exit 0; sleep 1; done; exit 1", None, 14).await.map_err(|e| Reason::Startup.classify(e))?;
        }
        let action = match req.action.as_str() {
            "prepare" | "refresh" => "probe",
            action => action,
        };
        let command = json!({"action":action, "process_id":receipt.process_id,
            "epoch":req.epoch, "body":req.body});
        let mut reply = self
            .dispatch(id, command)
            .await
            .map_err(|e| Reason::Dispatch.classify(e))?;
        if reply["process_id"] != receipt.process_id {
            return Err(Error::Managed(Reason::Dispatch));
        }
        validate_reply(req, &self.slot.name, &reply, (self.hubs.clock)())
            .map_err(|e| Reason::Lease.classify(e))?;
        if req.action == "refresh" {
            self.rotate().await?;
        }
        reply["identity_id"] = json!(self.identity);
        reply["tenant_user_id"] = json!(self.tenant);
        Ok(reply)
    }

    async fn exec(
        &self,
        id: &str,
        command: &str,
        input: Option<Vec<u8>>,
        secs: u64,
    ) -> Result<Vec<u8>, Error> {
        let out = self
            .hubs
            .boxd
            .exec(id, command, input, Duration::from_secs(secs))
            .await
            .map_err(|_| Error::Fleet)?;
        if !out.success() || out.stdout.len() > 4 * 1024 * 1024 {
            return Err(Error::Fleet);
        }
        Ok(out.stdout)
    }

    async fn dispatch(&self, id: &str, command: Value) -> Result<Value, Error> {
        const CALL: &str = "curl -q -fsS --noproxy '*' --max-time 40 --max-filesize 4194304 \
            -H @/var/lib/aura/runner.header -H 'Content-Type: application/json' --data-binary @- \
            http://127.0.0.1:8080/v1/queue/managed";
        let raw = self
            .exec(id, CALL, Some(command.to_string().into_bytes()), 42)
            .await?;
        let answer: Value = serde_json::from_slice(&raw).map_err(|_| Error::Fleet)?;
        if answer["name"] != self.slot.name
            || answer["instance_id"] != id
            || answer["repository"] != self.request.repository
            || answer["repository_id"] != self.request.repository_id
            || answer["target"] != self.request.target
            || answer["build"] != self.release.build
            || !answer["process_id"].as_str().is_some_and(process_id)
            || answer.get("lease").is_none()
            || answer.get("result").is_none()
        {
            return Err(Error::Fleet);
        }
        // Do not reflect unknown node fields to a device.
        Ok(
            json!({"name":answer["name"],"instance_id":id,"repository":answer["repository"],
            "repository_id":answer["repository_id"],"target":answer["target"],"build":answer["build"],
            "process_id":answer["process_id"],"lease":answer["lease"],"result":answer["result"]}),
        )
    }
}

fn validate_reply(req: &Request, name: &str, reply: &Value, now_ms: i64) -> Result<(), Error> {
    let lease = &reply["lease"];
    let owner = format!("runner:{name}");
    match req.action.as_str() {
        "prepare" if !reply["result"].is_null() => return Err(Error::Managed(Reason::Dispatch)),
        "prepare" | "stage" | "release-if-drained" if lease.is_null() => return Ok(()),
        "prepare" | "stage" | "release-if-drained" => return Err(Error::Fleet),
        _ => {}
    }
    let expiry: DateTime<Utc> =
        serde_json::from_value(lease["expires_at"].clone()).map_err(|_| Error::Fleet)?;
    let epoch = lease["epoch"].as_u64().ok_or(Error::Fleet)?;
    if epoch == 0
        || req.epoch.is_some_and(|expected| expected != epoch)
        || lease["owner"] != owner
        || expiry.timestamp_millis() <= now_ms
    {
        return Err(Error::Fleet);
    }
    Ok(())
}
