//! Account inventory and lifecycle. Mutations recheck ownership against the
//! immutable instance ID; a retired launch request never touches a machine.
mod diagnostics;
mod explain;
mod slots;
pub(super) use slots::inventory as account_inventory;
mod lifecycle;
pub(in crate::routes) mod model;
pub(in crate::routes) mod recovery;
use super::{
    configured, private, verify, view, AppState, Caller, CloudHubs, Error,
    NewHubVm, Vm, VmStatus, LABEL_ROLE, LABEL_USER,
};
use axum::{extract::State, response::Response, Json};
use diagnostics::Diagnostic;
#[cfg(test)]
use lifecycle::lifecycle;
use serde::de::IgnoredAny;
use serde::Deserialize;
use serde_json::{json, Value};

/// One `/v1/cloud/vms` request. `Select`, `Diagnose`, `Bootstrap` and
/// `Cancel` were the one-request launch path, retired for
/// `/v1/cloud/launches`: they accept whatever an old client sends, so that
/// it is told to update instead of getting a parse error.
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub(in crate::routes) enum Request {
    Select(IgnoredAny),
    Diagnose(IgnoredAny),
    Bootstrap(IgnoredAny),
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
    Cancel(IgnoredAny),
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

impl Request {
    /// Whether this action belonged to the retired launch path.
    fn is_retired(&self) -> bool {
        matches!(
            self,
            Self::Select(_) | Self::Diagnose(_) | Self::Bootstrap(_) | Self::Cancel(_)
        )
    }
}

struct Account {
    binding: Option<(String, String)>,
    generation: Option<String>,
    user: String,
    name: String,
    owner: String,
}

/// The account's primary machine name and owner label for the ZID
/// `subject`. Launch and lifecycle routes must derive the same names.
pub(in crate::routes) fn account_names(subject: &str) -> (String, String) {
    let account = Account::new(String::new(), subject);
    (account.name, account.owner)
}

impl Account {
    fn new(user: String, subject: &str) -> Self {
        let hash = blake3::hash(format!("aura-owner:zid:{subject}").as_bytes()).to_hex();
        Self {
            binding: None,
            generation: None,
            user,
            name: format!("aura-vm-{}", &hash[..32]),
            owner: hash[..8].into(),
        }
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
    // Never echo malformed credentials or account headers in extractor errors.
    let Ok(Json(request)) = body else {
        return Ok(diagnostics::invalid_request());
    };
    let log = diagnostics::RequestLog::start(&request);
    if request.is_retired() {
        return Ok(log.retired());
    }
    let mut diagnostic = Diagnostic::default();
    let result = dispatch(&state, caller, request, &mut diagnostic).await;
    let request_id = log.id().map(str::to_owned);
    log.finish(&diagnostic, result.is_err());
    result.or_else(|err| diagnostic.refusal(err, request_id.as_deref()))
}

/// The answer to `/v1/cloud/fleet`'s retired `bootstrap`, the same 410
/// `UPDATE_APP` as the retired `/vms` actions.
pub(super) fn retired_bootstrap() -> Response {
    diagnostics::RequestLog::named("fleet_bootstrap").retired()
}

async fn dispatch(
    state: &AppState,
    caller: Caller,
    request: Request,
    diagnostic: &mut Diagnostic,
) -> Result<Response, Error> {
    let (hubs, tenant) = lifecycle::authorize(state, &caller, &request, diagnostic).await?;
    let account = Account::new(tenant.user_id.to_string(), caller.user.as_str());
    diagnostic.vm = Some(account.name.clone());
    let result = match request {
        Request::Model {
            name,
            agent,
            generation,
            route,
        } => {
            diagnostic.stage = "model_access";
            let account = account.target(hubs, tenant, &name).await?;
            model::authorize(state, &caller, &account, &name, &agent, &generation, route).await?
        }
        Request::List { name } if name.is_empty() => {
            diagnostic.stage = "reservation_occupied";
            json!({"machines":account_inventory(hubs,tenant,caller.user.as_str()).await?})
        }
        action => lifecycle::named(hubs, tenant, account, action, diagnostic).await?,
    };
    Ok(private(&result))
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

#[cfg(test)]
mod tests;
