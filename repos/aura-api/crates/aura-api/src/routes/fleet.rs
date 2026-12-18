//! Pre-activation fleet slots. A fresh device sign-in selects a finite server
//! roster; it grants no access to the rest of the Boxd account. A slot never
//! changes owners. Treat name/label mismatches as conflicts, not as permission
//! to adopt or delete an existing machine. `bootstrap` is retired (410
//! `UPDATE_APP`): launches go through `/v1/cloud/launches`.
//!
//! Operators can distinguish roster/release
//! selection (`enrollment`), filtered inventory fetch (`upstream_list`) and a slot
//! that cannot be bound or verified (`vm_binding`). Log only fixed stages without
//! request spans: labels, identities and provider errors may contain secrets.

mod agents;
mod bootstrap;
/// The node start script, shared with the launch routes (`routes::launch`).
pub(super) use bootstrap::run_node;
pub(super) mod catalog;
mod channel;
pub(super) mod images;
mod managed;
pub(super) mod vms;
use super::cloud_hub::{configured, private, CloudHubError as Error};
use crate::auth::Caller;
use crate::cloud_hubs::boxd::{LABEL_ROLE, LABEL_USER, ROLE_BUILD_PROVIDER, ROLE_QUEUE_RUNNER};
use crate::cloud_hubs::{CloudHubs, NewHubVm, Vm, VmStatus};
use crate::state::AppState;
use aura_hub_client::is_machine_name;
use axum::{body::Bytes, extract::State, response::Response};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub(super) mod runner;
type Labels = BTreeMap<String, String>;
type Slots = BTreeMap<String, Labels>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    action: Action,
    name: String,
    agent: Option<String>,
    owner: Option<String>,
}

/// Only the action of a request, whatever else it carries: enough to tell
/// an old client's `bootstrap`, retired for `/v1/cloud/launches`, apart.
#[derive(Deserialize)]
struct Tag {
    action: String,
}

#[derive(Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Action {
    List,
    Get,
    Ensure,
    Wake,
    Hibernate,
    Destroy,
}

/// Keep enrollment evidence out of request spans and client responses.
fn enrollment_refused(reason: &'static str) -> Error {
    tracing::warn!(parent: None, reason, "managed fleet enrollment refused");
    Error::Fleet
}

enum ListStage {
    Enrollment,
    UpstreamList,
    VmBinding,
}

impl ListStage {
    fn warn(self) {
        let stage = match self {
            Self::Enrollment => "enrollment",
            Self::UpstreamList => "upstream_list",
            Self::VmBinding => "vm_binding",
        };
        tracing::warn!(parent: None, stage, "managed fleet list refused");
    }
}

pub(super) async fn handle(
    State(state): State<AppState>,
    caller: Caller,
    body: Bytes,
) -> Result<Response, Error> {
    if serde_json::from_slice::<Tag>(&body).is_ok_and(|tag| tag.action == "bootstrap") {
        return Ok(vms::retired_bootstrap());
    }
    if !caller.is_fresh() {
        return Err(Error::NotFresh);
    }
    let hubs = configured(&state)?;
    let request: Request = serde_json::from_slice(&body).map_err(|_| Error::Fleet)?;
    let tenant = state.accounts.sign_in(&caller.user).await?;
    let action = request.action;
    if request.agent.is_some()
        || request.owner.is_some()
        || (action == Action::List) != request.name.is_empty()
    {
        return Err(Error::Fleet);
    }
    if request.name.starts_with("aura-vm-")
        || (request.name.starts_with("aura-agent-")
            && hubs
                .makings
                .account_vm(tenant)
                .await?
                .is_some_and(|(name, _)| name == request.name))
    {
        let name = request.name;
        let operation = match action {
            Action::Get => vms::Request::Get { name },
            Action::Wake => vms::Request::Wake { name },
            Action::Hibernate => vms::Request::Hibernate { name },
            Action::Destroy => vms::Request::Destroy { name },
            _ => return Err(Error::Fleet),
        };
        return vms::handle(State(state), caller, Ok(axum::Json(operation))).await;
    }
    let slots = agents::slots(&state, hubs, &caller, tenant, &request)
        .await
        .inspect_err(|_| {
            if action == Action::List {
                ListStage::Enrollment.warn();
            }
        })?;
    respond(hubs, request, &slots, tenant, caller.user.as_str()).await
}

async fn respond(
    hubs: &CloudHubs,
    request: Request,
    slots: &Slots,
    tenant: aura_db::Tenant,
    subject: &str,
) -> Result<Response, Error> {
    let user = tenant.user_id.to_string();
    let name = request.name;
    let action = request.action;
    let machines = if action == Action::List && name.is_empty() {
        let mut rows = inventory(hubs, slots, &user).await?;
        rows.extend(vms::account_inventory(hubs, tenant, subject).await?);
        rows
    } else {
        let fallback;
        let labels = if let Some(labels) = slots.get(&name) {
            labels
        } else {
            fallback = agents::cleanup(hubs, action, &name, &user).await?;
            &fallback
        };
        let slot = binding(&name, labels, &user)?;
        apply(hubs, action, &slot).await?.into_iter().collect()
    };
    Ok(private(&json!({"machines": machines})))
}

fn binding(name: &str, labels: &Labels, user: &str) -> Result<NewHubVm, Error> {
    if !is_machine_name(name)
        || !matches!(
            labels.get(LABEL_ROLE).map(String::as_str),
            Some(ROLE_BUILD_PROVIDER | ROLE_QUEUE_RUNNER | "agent" | "coordinator")
        )
    {
        return Err(Error::Fleet);
    }
    let mut labels = labels.clone();
    labels.insert(LABEL_USER.into(), user.into());
    labels.insert("aura.managed".into(), "fleet-v1".into());
    Ok(NewHubVm {
        name: name.into(),
        size: "2x8".into(),
        labels,
    })
}

fn verify(vm: &Vm, slot: &NewHubVm) -> Result<(), Error> {
    if vm.name == slot.name && vm.isolated && !vm.shared && vm.labels == slot.labels {
        Ok(())
    } else {
        Err(Error::Fleet)
    }
}

fn view(vm: &Vm) -> Value {
    let status = match vm.status {
        VmStatus::Running => "running",
        VmStatus::Stopped => "hibernated",
        VmStatus::Starting | VmStatus::Other(_) => "starting",
    };
    json!({"name":vm.name,"labels":vm.labels,"domain":vm.domain,"region":vm.region,"status":status})
}

async fn inventory(hubs: &CloudHubs, slots: &Slots, user: &str) -> Result<Vec<Value>, Error> {
    let machines = hubs
        .boxd
        .list(&[(LABEL_USER, user), ("aura.managed", "fleet-v1")])
        .await
        .map_err(|error| inventory_error(&error))?;
    let mut visible = Vec::new();
    for vm in machines {
        if let Some(labels) = slots.get(&vm.name) {
            binding(&vm.name, labels, user)
                .and_then(|slot| verify(&vm, &slot))
                .inspect_err(|_| ListStage::VmBinding.warn())?;
            visible.push(view(&vm));
        } else if agents::retired(&vm, user) {
            visible.push(view(&vm));
        }
    }
    Ok(visible)
}

// A failed read is safe to retry when Boxd is down. Do not return Boxd
// details or apply this rule to one-shot allocations with unknown outcomes.
fn inventory_error(error: &crate::cloud_hubs::BoxdError) -> Error {
    ListStage::UpstreamList.warn();
    if error.is_transient() {
        Error::Boxd("Fleet inventory temporarily unavailable".into(), true)
    } else {
        Error::Fleet
    }
}

async fn apply(hubs: &CloudHubs, action: Action, slot: &NewHubVm) -> Result<Option<Value>, Error> {
    // Dedicated candidates are allocated only with an approved snapshot,
    // a scoped repository grant and a process-bound installation receipt.
    if action == Action::Ensure
        && slot
            .labels
            .get(LABEL_ROLE)
            .is_some_and(|role| role == "agent")
    {
        return Err(Error::Fleet);
    }
    if slot.labels.contains_key(managed::ROLLOUT) && action != Action::Get {
        return Err(Error::Fleet);
    }
    // A name-based request cannot prove the queue has a healthy, fenced
    // successor. Never let a stale client implement replacement by deleting
    // or sleeping the incumbent, even if it is enrolled to this owner.
    if matches!(action, Action::Destroy | Action::Hibernate)
        && slot
            .labels
            .get(LABEL_ROLE)
            .is_some_and(|role| role == ROLE_QUEUE_RUNNER)
    {
        return Err(Error::Fleet);
    }
    let boxd = &hubs.boxd;
    let existing = boxd.get(&slot.name).await.map_err(|_| Error::Fleet)?;
    let vm = match (existing, action) {
        (None, Action::Ensure) => boxd.create(slot).await.map_err(|_| Error::Fleet)?,
        (None, Action::Get | Action::Destroy) => return Ok(None),
        (None, _) => return Err(Error::Fleet),
        (Some(vm), _) => vm,
    };
    verify(&vm, slot)?;
    match action {
        Action::List => Err(Error::Fleet),
        Action::Get | Action::Ensure => Ok(Some(view(&vm))),
        Action::Wake | Action::Hibernate | Action::Destroy => {
            let id = mutation_target(hubs, slot).await?;
            match action {
                Action::Wake => boxd.start(&id).await,
                Action::Hibernate => boxd.hibernate(&id).await,
                _ => boxd.destroy(&id).await,
            }
            .map_err(|_| Error::Fleet)?;
            Ok(None)
        }
    }
}

async fn mutation_target(hubs: &CloudHubs, slot: &NewHubVm) -> Result<String, Error> {
    if slot
        .labels
        .get(LABEL_ROLE)
        .is_none_or(|role| role != "agent")
    {
        return Ok(slot.name.clone());
    }
    let (current, id) = hubs
        .boxd
        .runner_instance(&slot.name)
        .await
        .map_err(|_| Error::Fleet)?;
    verify(&current, slot)?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud_hubs::BoxdError;

    #[test]
    fn list_outage_is_retryable_but_denial_stays_closed() {
        let op = "ListVms";
        let error = inventory_error(&BoxdError::Unavailable {
            op,
            why: "private".into(),
        });
        assert!(matches!(error, Error::Boxd(_, true)));
        assert!(!error.to_string().contains("private"));
        assert!(matches!(
            inventory_error(&BoxdError::PermissionDenied { op }),
            Error::Fleet
        ));
    }
}
