//! Account reservations commit before create across both name schemes.
//! Unknown create outcomes stay reserved until operator reconciliation.
//! Only a fresh create receipt authorizes claim; never adopt a namesake.
mod diagnostics;
use super::{
    bootstrap, configured, images, private, verify, view, AppState, Caller, CloudHubs, Error,
    NewHubVm, Vm, VmStatus, LABEL_ROLE, LABEL_USER,
};
use crate::cloud_hubs::boxd::BuildSnapshot;
use axum::{extract::State, response::Response, Json};
use diagnostics::Diagnostic;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub(in crate::routes) enum Request {
    Select {},
    Bootstrap {
        name: String,
        agent: String,
        owner: String,
        install: String,
        sha256: String,
    },
    List {
        name: String,
    },
    Get {
        name: String,
    },
    Cancel { name: String, generation: String },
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

struct Account {
    generation: Option<String>,
    user: String,
    name: String,
    owner: String,
}

impl Account {
    fn new(user: String, subject: &str) -> Self {
        let hash = blake3::hash(format!("aura-owner:zid:{subject}").as_bytes()).to_hex();
        Self {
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

    fn slot(&self, agent: &str, install: &str, image: &BuildSnapshot) -> Result<NewHubVm, Error> {
        if !crate::config::is_sha256(agent)
            || !(1..=32).contains(&install.len())
            || !install
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(Error::Fleet);
        }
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

    async fn reserved(mut self, hubs: &CloudHubs, tenant: aura_db::Tenant) -> Result<Self, Error> {
        if let Some((name, generation)) = hubs.makings.account_vm(tenant).await? {
            if name != self.name && !name.starts_with("aura-agent-") {
                return Err(Error::Fleet);
            }
            self.name = name;
            self.generation = Some(generation);
        }
        Ok(self)
    }

    fn verify(&self, vm: &Vm) -> Result<(), Error> {
        if self.name.starts_with("aura-agent-") {
            let agent = vm.labels.get("aura.agent").ok_or(Error::Fleet)?;
            let install = super::agents::install(&self.name, agent)?;
            if !vm.has_label("aura.install", &install) {
                return Err(Error::Fleet);
            }
        }
        if vm.name != self.name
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
    Json(request): Json<Request>,
) -> Result<Response, Error> {
    let log = diagnostics::RequestLog::start(&request);
    let mut diagnostic = Diagnostic::default();
    let result = dispatch(&state, caller, request, &mut diagnostic).await;
    log.finish(&diagnostic, result.is_err());
    result
}

async fn dispatch(
    state: &AppState,
    caller: Caller,
    request: Request,
    diagnostic: &mut Diagnostic,
) -> Result<Response, Error> {
    if !caller.is_fresh() {
        return Err(Error::NotFresh);
    }
    diagnostic.stage = "configuration";
    let hubs = configured(state)?;
    diagnostic.stage = "account_lookup";
    let tenant = state
        .accounts
        .find(&caller.user)
        .await?
        .ok_or(Error::Fleet)?;
    let account = Account::new(tenant.user_id.to_string(), caller.user.as_str());
    if matches!(request, Request::Bootstrap { .. } | Request::Wake { .. }) {
        writer(state, tenant, diagnostic).await?;
    }
    diagnostic.stage = "image_selection";
    let result = match request {
        Request::Select {} => {
            let image = images::selected(state.uploads.as_deref().ok_or(Error::NoRelease)?).await?;
            json!({"name":account.name,"build":image.build,"commit":image.commit,"sha256":image.sha256})
        }
        Request::Bootstrap {
            name,
            agent,
            owner,
            install,
            sha256,
        } => {
            let image = images::selected(state.uploads.as_deref().ok_or(Error::NoRelease)?).await?;
            account.validate_pin(&owner, &name, &sha256, &image, diagnostic)?;
            diagnostic.stage = "slot_validation";
            let slot = account.slot(&agent, &install, &image)?;
            launch(hubs, tenant, &account, slot, &image, diagnostic).await?
        }
        action => {
            diagnostic.stage = "reservation_lookup";
            let account = account.reserved(hubs, tenant).await?;
            lifecycle(hubs, tenant, &account, action, diagnostic).await?
        }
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

async fn launch(
    hubs: &CloudHubs,
    tenant: aura_db::Tenant,
    account: &Account,
    mut slot: NewHubVm,
    image: &BuildSnapshot,
    diagnostic: &mut Diagnostic,
) -> Result<Value, Error> {
    diagnostic.stage = "snapshot_ready";
    ready(hubs, image).await?;
    // Pre-migration native machines have no reservation. A historical
    // namesake must also fail before we consume any capacity.
    for name in [&account.name, &slot.name] {
        diagnostic.stage = "namesake_lookup";
        if hubs
            .boxd
            .get(name)
            .await
            .map_err(|_| Error::Fleet)?
            .is_some()
        {
            diagnostic.stage = "namesake_exists";
            return Err(Error::Fleet);
        }
        if account.name == slot.name {
            break;
        }
    }
    diagnostic.stage = "generation";
    let generation = bootstrap::token()?;
    slot.labels.insert(GENERATION.into(), generation.clone());
    diagnostic.stage = "reservation";
    if !hubs
        .makings
        .reserve_vm(tenant, &slot.name, &generation)
        .await?
    {
        return Err(Error::Fleet);
    }
    restore(hubs, &slot, image, &account.owner, tenant, diagnostic).await
}

async fn lifecycle(
    hubs: &CloudHubs,
    tenant: aura_db::Tenant,
    account: &Account,
    action: Request,
    diagnostic: &mut Diagnostic,
) -> Result<Value, Error> {
    diagnostic.stage = "lifecycle_name";
    match &action {
        Request::List { name } if name.is_empty() => (),
        Request::Get { name }
        | Request::Destroy { name }
        | Request::Wake { name }
        | Request::Hibernate { name }
            if name == &account.name => {}
        _ => return Err(Error::Fleet),
    }
    let boxd = &hubs.boxd;
    let empty = json!({"machines":[]});
    diagnostic.stage = "current_instance";
    let Some((vm, id)) = current(hubs, account).await? else {
        diagnostic.stage = "instance_missing";
        return if matches!(action, Request::Wake { .. } | Request::Hibernate { .. }) {
            Err(Error::Fleet)
        } else {
            Ok(empty)
        };
    };
    diagnostic.stage = "lifecycle_operation";
    match action {
        Request::Get { .. } | Request::List { .. } => return Ok(json!({"machines":[view(&vm)]})),
        Request::Destroy { .. } => boxd.destroy(&id).await,
        Request::Hibernate { .. } => boxd.hibernate(&id).await,
        Request::Wake { .. } => boxd.start(&id).await,
        _ => return Err(Error::Fleet),
    }
    .map_err(|_| Error::Fleet)?;
    if matches!(action, Request::Destroy { .. }) {
        if let Some(generation) = &account.generation {
            diagnostic.stage = "reservation_release";
            hubs.makings.release_vm(tenant, generation).await?;
        }
    }
    Ok(empty)
}

pub(super) async fn account_machine(
    hubs: &CloudHubs,
    tenant: aura_db::Tenant,
    subject: &str,
) -> Result<Option<Vm>, Error> {
    let account = Account::new(tenant.user_id.to_string(), subject)
        .reserved(hubs, tenant)
        .await?;
    Ok(current(hubs, &account).await?.map(|(vm, _)| vm))
}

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
    owner: &str,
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
        diagnostic.stage = "running_recheck";
        let vm = running(hubs, slot, &id, diagnostic).await?;
        diagnostic.stage = "claim";
        let receipt = bootstrap::claim(hubs, &vm, &id, &image.build, owner, &url).await?;
        diagnostic.stage = "retain";
        hubs.boxd
            .retain_claimed(&id)
            .await
            .map_err(|_| Error::Fleet)?;
        Ok(receipt)
    }
    .await;
    if result.is_err() {
        if hubs.boxd.destroy(&id).await.is_err() {
            diagnostic.cleanup = "destroy_uncertain";
            tracing::warn!(parent: None, "unclaimed image instance needs reconciliation");
        } else if let Some(generation) = slot.labels.get(GENERATION) {
            // An ambiguous commit must not replace the launch error or trigger a retry.
            diagnostic.cleanup = match hubs.makings.release_vm(tenant, generation).await {
                Ok(()) => "destroy_confirmed",
                Err(_) => "release_uncertain",
            };
        } else {
            diagnostic.cleanup = "generation_missing";
        }
    }
    result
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
