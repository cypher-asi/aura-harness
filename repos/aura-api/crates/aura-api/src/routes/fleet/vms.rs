//! Account reservations commit before create across both name schemes.
//! Unknown create outcomes stay reserved until operator reconciliation.
//! Only a fresh create receipt authorizes claim; never adopt a namesake.
mod diagnostics;
mod explain;
mod slots;
pub(super) use slots::inventory as account_inventory;
mod lifecycle;
pub(in crate::routes) mod model;
pub(in crate::routes) mod recovery;
use super::{
    bootstrap, configured, images, private, verify, view, AppState, Caller, CloudHubs, Error,
    NewHubVm, Vm, VmStatus, LABEL_ROLE, LABEL_USER,
};
use crate::cloud_hubs::boxd::BuildSnapshot;
use crate::routes::agent_caller::AgentCaller;
use axum::{extract::State, response::Response, Json};
use diagnostics::Diagnostic;
#[cfg(test)]
use lifecycle::lifecycle;
use serde::Deserialize;
use serde_json::{json, Value};
use slots::launch;
use std::time::Duration;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub(in crate::routes) enum Request {
    Select {
        agent: Option<String>,
    },
    Diagnose {},
    Bootstrap(Bootstrap),
    Model {
        name: String,
        agent: String,
        generation: String,
        route: model::Route,
    },
    List {
        name: String,
    },
    Get {
        name: String,
    },
    Cancel {
        name: String,
        generation: String,
    },
    Destroy {
        name: String,
    },
    Hibernate {
        name: String,
    },
    Wake {
        name: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::routes) struct Bootstrap {
    name: String,
    agent: String,
    owner: String,
    install: String,
    sha256: String,
    plan: Option<model::Plan>,
}

struct Account {
    ordinal: i16,
    binding: Option<(String, String)>,
    plan: Option<model::Plan>,
    recovery: Option<crate::config::Secret>,
    generation: Option<String>,
    user: String,
    name: String,
    owner: String,
}

/// The account's primary machine name and owner label for the ZID
/// `subject`: what the old path names machines by, and the launch routes
/// too, so both paths name one account's machines alike.
pub(in crate::routes) fn account_names(subject: &str) -> (String, String) {
    let account = Account::new(String::new(), subject);
    (account.name, account.owner)
}

impl Account {
    fn new(user: String, subject: &str) -> Self {
        let hash = blake3::hash(format!("aura-owner:zid:{subject}").as_bytes()).to_hex();
        Self {
            ordinal: 0,
            binding: None,
            plan: None,
            recovery: None,
            generation: None,
            user,
            name: format!("aura-vm-{}", &hash[..32]),
            owner: hash[..8].into(),
        }
    }

    fn validate_pin(
        &self,
        owner: &str,
        name: &str,
        sha256: &str,
        image: &BuildSnapshot,
        diagnostic: &mut Diagnostic,
    ) -> Result<(), Error> {
        diagnostic.stage = "owner_mismatch";
        if owner != self.owner {
            return Err(Error::Fleet);
        }
        diagnostic.stage = "name_mismatch";
        if name != self.name {
            return Err(Error::Fleet);
        }
        diagnostic.stage = "digest_mismatch";
        if sha256 != image.sha256 {
            return Err(Error::Fleet);
        }
        Ok(())
    }

    fn validate_member(agent: &str, install: &str) -> Result<(), Error> {
        if !crate::config::is_sha256(agent)
            || !(1..=32).contains(&install.len())
            || !install
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(Error::Fleet);
        }
        Ok(())
    }

    fn slot(&self, agent: &str, install: &str, image: &BuildSnapshot) -> Result<NewHubVm, Error> {
        Self::validate_member(agent, install)?;
        Ok(NewHubVm {
            name: self.name.clone(),
            size: "2x8".into(),
            labels: [
                (LABEL_USER.into(), self.user.clone()),
                (LABEL_ROLE.into(), "agent".into()),
                ("aura.managed".into(), "image-v1".into()),
                ("aura.owner".into(), self.owner.clone()),
                ("aura.install".into(), install.into()),
                ("aura.agent".into(), agent.into()),
                ("aura.release".into(), image.sha256.clone()),
                ("aura.build".into(), image.build.clone()),
                ("aura.commit".into(), image.commit.clone()),
            ]
            .into(),
        })
    }

    fn verify(&self, vm: &Vm) -> Result<(), Error> {
        if self.name.starts_with("aura-agent-") {
            let agent = vm.labels.get("aura.agent").ok_or(Error::Fleet)?;
            let install = super::agents::install(&self.name, agent)?;
            if !vm.has_label("aura.install", &install) {
                return Err(Error::Fleet);
            }
        }
        if self.binding.as_ref().is_some_and(|(agent, install)| {
            !vm.has_label("aura.agent", agent) || !vm.has_label("aura.install", install)
        }) || vm.name != self.name
            || vm.labels.get(GENERATION) != self.generation.as_ref()
            || vm.shared
            || !vm.isolated
            || !vm.has_label(LABEL_USER, &self.user)
            || !vm.has_label(LABEL_ROLE, "agent")
            || !vm.has_label("aura.owner", &self.owner)
            || !vm.has_label("aura.managed", "image-v1")
        {
            return Err(Error::Fleet);
        }
        Ok(())
    }
}

pub(in crate::routes) async fn handle(
    State(state): State<AppState>,
    caller: Caller,
    body: Result<Json<Request>, axum::extract::rejection::JsonRejection>,
) -> Result<Response, Error> {
    account_request(State(state), caller.into(), body).await
}

pub(in crate::routes) async fn account_request(
    State(state): State<AppState>,
    caller: AgentCaller,
    body: Result<Json<Request>, axum::extract::rejection::JsonRejection>,
) -> Result<Response, Error> {
    // Never echo malformed credentials or account headers in extractor errors.
    let Ok(Json(request)) = body else {
        return Ok(diagnostics::invalid_request());
    };
    let log = diagnostics::RequestLog::start(&request);
    let mut diagnostic = Diagnostic::default();
    let result = dispatch(&state, caller, request, &mut diagnostic).await;
    let request_id = log.id().map(str::to_owned);
    log.finish(&diagnostic, result.is_err());
    result.or_else(|err| diagnostic.refusal(err, request_id.as_deref()))
}

async fn dispatch(
    state: &AppState,
    caller: AgentCaller,
    request: Request,
    diagnostic: &mut Diagnostic,
) -> Result<Response, Error> {
    check_delegation(&caller, &request)?;
    let (hubs, tenant) = lifecycle::authorize(state, &caller, &request, diagnostic).await?;
    let mut account = Account::new(tenant.user_id.to_string(), caller.user.as_str());
    diagnostic.vm = Some(account.name.clone());
    let result = match request {
        Request::Diagnose {} => {
            diagnostic.stage = "slot_comparison";
            diagnostics::compare(hubs, tenant, account).await
        }
        Request::Select { agent } => {
            account
                .selection(state, hubs, tenant, agent.as_deref(), diagnostic)
                .await?
        }
        Request::Bootstrap(bootstrap) => {
            bootstrap
                .launch(state, hubs, tenant, account, diagnostic)
                .await?
        }
        Request::Model {
            name,
            agent,
            generation,
            route,
        } => {
            diagnostic.stage = "model_access";
            let account = account.target(hubs, tenant, &name).await?;
            model::authorize(
                state,
                &caller,
                &account,
                &agent,
                &generation,
                route,
                diagnostic,
            )
            .await?
        }
        Request::List { name } if name.is_empty() => {
            diagnostic.stage = "reservation_occupied";
            json!({"machines":account_inventory(hubs,tenant,caller.user.as_str()).await?})
        }
        action => lifecycle::named(hubs, tenant, account, action, diagnostic).await?,
    };
    Ok(private(&result))
}

fn check_delegation(caller: &AgentCaller, request: &Request) -> Result<(), Error> {
    // Hub launches go through the launch protocol, never legacy bootstrap
    // or operator diagnostics. Account actions still verify reservations.
    if caller.delegated()
        && matches!(
            request,
            Request::Diagnose {} | Request::Bootstrap(_) | Request::Select { .. }
        )
    {
        return Err(Error::Fleet);
    }
    Ok(())
}

async fn writer(
    state: &AppState,
    tenant: aura_db::Tenant,
    diagnostic: &mut Diagnostic,
) -> Result<(), Error> {
    diagnostic.stage = "github_link_lookup";
    let link = state.github_links.get(tenant).await?;
    diagnostic.stage = "github_link_missing";
    let link = link.ok_or(Error::Fleet)?;
    diagnostic.stage = "github_configuration";
    let github = state.github.as_ref().ok_or(Error::Fleet)?;
    diagnostic.stage = "writer_lookup";
    if !github
        .project_writer(&link)
        .await
        .map_err(|_| Error::Fleet)?
    {
        diagnostic.stage = "writer_denied";
        return Err(Error::Fleet);
    }
    Ok(())
}

/// The old client attests the requested name, DNS host and node ID together.
pub(super) async fn legacy_start(
    state: &AppState,
    hubs: &CloudHubs,
    tenant: aura_db::Tenant,
    subject: &str,
    request: super::Request,
) -> Result<Response, Error> {
    let account = Account::new(tenant.user_id.to_string(), subject);
    let agent = request.agent.ok_or(Error::Fleet)?;
    let install = super::agents::install(&request.name, &agent)?;
    if request.owner.as_deref() != Some(&account.owner) {
        return Err(Error::Fleet);
    }
    let mut diagnostic = Diagnostic::default();
    writer(state, tenant, &mut diagnostic).await?;
    let image = images::selected(state.uploads.as_deref().ok_or(Error::NoRelease)?).await?;
    let mut slot = account.slot(&agent, &install, &image)?;
    slot.name = request.name;
    Ok(private(
        &launch(hubs, tenant, &account, slot, &image, &mut diagnostic).await?,
    ))
}

const GENERATION: &str = "aura.generation";

async fn current(hubs: &CloudHubs, account: &Account) -> Result<Option<(Vm, String)>, Error> {
    let boxd = &hubs.boxd;
    let Some(vm) = boxd.get(&account.name).await.map_err(|_| Error::Fleet)? else {
        return Ok(None);
    };
    account.verify(&vm)?;
    let (vm, id) = boxd
        .runner_instance(&account.name)
        .await
        .map_err(|_| Error::Fleet)?;
    account.verify(&vm)?;
    Ok(Some((vm, id)))
}

async fn ready(hubs: &CloudHubs, image: &BuildSnapshot) -> Result<(), Error> {
    if !hubs
        .boxd
        .ready(&image.snapshot)
        .await
        .map_err(|_| Error::NoRelease)?
    {
        return Err(Error::NoRelease);
    }
    Ok(())
}

async fn restore(
    hubs: &CloudHubs,
    slot: &NewHubVm,
    image: &BuildSnapshot,
    account: &Account,
    tenant: aura_db::Tenant,
    diagnostic: &mut Diagnostic,
) -> Result<Value, Error> {
    diagnostic.stage = "restore";
    diagnostic.cleanup = "create_uncertain";
    let (vm, id) = hubs
        .boxd
        .build_machine(slot, Some(&image.snapshot))
        .await
        .map_err(|_| Error::Fleet)?;
    diagnostic.cleanup = "none";
    let result = async {
        diagnostic.stage = "restore_binding";
        verify(&vm, slot)?;
        diagnostic.stage = "snapshot_recheck";
        ready(hubs, image).await?;
        diagnostic.stage = "running";
        let vm = running(hubs, slot, &id, diagnostic).await?;
        let url = start_node(hubs, &vm, &id, image, diagnostic).await?;
        let plans = model::attach(hubs, slot, account, &id, diagnostic).await?;
        diagnostic.stage = "running_recheck";
        let vm = running(hubs, slot, &id, diagnostic).await?;
        diagnostic.stage = if plans.is_empty() {
            "claim"
        } else {
            "plan_claim"
        };
        let receipt =
            bootstrap::claim(hubs, &vm, &id, &image.build, &account.owner, &url, plans).await?;
        configure_node_proxy(hubs, &id, diagnostic).await?;
        diagnostic.stage = "retain";
        hubs.boxd
            .retain_claimed(&id)
            .await
            .map_err(|_| Error::Fleet)?;
        recovery::provision(hubs, tenant, slot, &id, account, &receipt).await?;
        Ok(receipt)
    }
    .await;
    if result.is_err() {
        diagnostic.cleanup = lifecycle::rollback(hubs, tenant, &id, slot, &account.owner).await;
    }
    result
}

// The claim is local. Pin the public route to the authenticated node
// before removing any browser challenge inherited from the snapshot.
async fn configure_node_proxy(
    hubs: &CloudHubs,
    id: &str,
    diagnostic: &mut Diagnostic,
) -> Result<(), Error> {
    diagnostic.stage = "proxy_port";
    hubs.boxd
        .pin_node_port(id)
        .await
        .map_err(|_| Error::Fleet)?;
    diagnostic.stage = "proxy_challenge";
    hubs.boxd
        .disable_node_challenge(id)
        .await
        .map_err(|_| Error::Fleet)
}

async fn start_node(
    hubs: &CloudHubs,
    vm: &Vm,
    id: &str,
    image: &BuildSnapshot,
    diagnostic: &mut Diagnostic,
) -> Result<String, Error> {
    diagnostic.stage = "domain";
    let url = format!("https://{}", bootstrap::domain(vm)?);
    let command = format!(
        "set -eu\numask 077\necho '{}  /usr/local/bin/aura' | sha256sum -c --status\n{}",
        image.sha256,
        bootstrap::run_node("0.0.0.0")
    );
    diagnostic.stage = "node_exec";
    let out = hubs
        .boxd
        .exec(id, &command, None, Duration::from_secs(14))
        .await
        .map_err(|_| Error::Fleet)?;
    diagnostic.stage = "node_start";
    if !out.success() {
        return Err(Error::Fleet);
    }
    Ok(url)
}

async fn running(
    hubs: &CloudHubs,
    slot: &NewHubVm,
    id: &str,
    diagnostic: &mut Diagnostic,
) -> Result<Vm, Error> {
    for _ in 0..10 {
        let (vm, current) = hubs
            .boxd
            .runner_instance(&slot.name)
            .await
            .map_err(|_| Error::Fleet)?;
        verify(&vm, slot)?;
        if current != id {
            return Err(Error::Fleet);
        }
        if vm.status == VmStatus::Running && !vm.domain.is_empty() {
            return Ok(vm);
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
    diagnostic.stage = "running_timeout";
    Err(Error::Fleet)
}

#[cfg(test)]
mod tests;
