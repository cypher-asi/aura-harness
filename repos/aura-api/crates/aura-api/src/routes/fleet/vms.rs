//! Ordinary account machines. Boxd's atomic name reservation gives each
//! account one slot regardless of install, agent or concurrent requests.
//! Only a fresh create receipt authorizes claim; never adopt a namesake.
use super::{
    bootstrap, configured, images, private, verify, view, AppState, Caller, CloudHubs, Error,
    NewHubVm, Vm, VmStatus, LABEL_ROLE, LABEL_USER,
};
use crate::cloud_hubs::boxd::BuildSnapshot;
use axum::{extract::State, response::Response, Json};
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
    user: String,
    name: String,
    owner: String,
}

impl Account {
    fn new(user: String, subject: &str) -> Self {
        let hash = blake3::hash(format!("aura-owner:zid:{subject}").as_bytes()).to_hex();
        Self {
            user,
            name: format!("aura-vm-{}", &hash[..32]),
            owner: hash[..8].into(),
        }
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

    fn verify(&self, vm: &Vm) -> Result<(), Error> {
        if vm.name != self.name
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
    if !caller.is_fresh() {
        return Err(Error::NotFresh);
    }
    let hubs = configured(&state)?;
    let tenant = state
        .accounts
        .find(&caller.user)
        .await?
        .ok_or(Error::Fleet)?;
    let account = Account::new(tenant.user_id.to_string(), caller.user.as_str());
    if matches!(request, Request::Bootstrap { .. } | Request::Wake { .. }) {
        writer(&state, tenant).await?;
    }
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
            if owner != account.owner || name != account.name || sha256 != image.sha256 {
                return Err(Error::Fleet);
            }
            let slot = account.slot(&agent, &install, &image)?;
            restore(hubs, &slot, &image, &owner).await?
        }
        action => lifecycle(hubs, &account, action).await?,
    };
    Ok(private(&result))
}

pub(super) async fn writer(state: &AppState, tenant: aura_db::Tenant) -> Result<(), Error> {
    let link = state.github_links.get(tenant).await?.ok_or(Error::Fleet)?;
    if !state
        .github
        .as_ref()
        .ok_or(Error::Fleet)?
        .project_writer(&link)
        .await
        .map_err(|_| Error::Fleet)?
    {
        return Err(Error::Fleet);
    }
    Ok(())
}

/// Old clients send a deterministic installation name. Validate it but
/// reserve the same provider name as a native /vms launch, never a second VM.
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
    writer(state, tenant).await?;
    let image = images::selected(state.uploads.as_deref().ok_or(Error::NoRelease)?).await?;
    let slot = account.slot(&agent, &install, &image)?;
    Ok(private(
        &restore(hubs, &slot, &image, &account.owner).await?,
    ))
}

async fn lifecycle(hubs: &CloudHubs, account: &Account, action: Request) -> Result<Value, Error> {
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
    let Some((vm, id)) = current(hubs, account).await? else {
        return if matches!(action, Request::Wake { .. } | Request::Hibernate { .. }) {
            Err(Error::Fleet)
        } else {
            Ok(empty)
        };
    };
    match action {
        Request::Get { .. } | Request::List { .. } => return Ok(json!({"machines":[view(&vm)]})),
        Request::Destroy { .. } => boxd.destroy(&id).await,
        Request::Hibernate { .. } => boxd.hibernate(&id).await,
        Request::Wake { .. } => boxd.start(&id).await,
        _ => return Err(Error::Fleet),
    }
    .map_err(|_| Error::Fleet)?;
    Ok(empty)
}

pub(super) async fn account_machine(
    hubs: &CloudHubs,
    user: String,
    subject: &str,
) -> Result<Option<Vm>, Error> {
    let account = Account::new(user, subject);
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
) -> Result<Value, Error> {
    ready(hubs, image).await?;
    let (vm, id) = hubs
        .boxd
        .build_machine(slot, Some(&image.snapshot))
        .await
        .map_err(|_| Error::Fleet)?;
    let result = async {
        verify(&vm, slot)?;
        ready(hubs, image).await?;
        let vm = running(hubs, slot, &id).await?;
        let url = format!("https://{}", bootstrap::domain(&vm)?);
        let command = format!(
            "set -eu\numask 077\necho '{}  /usr/local/bin/aura' | sha256sum -c --status\n{}",
            image.sha256,
            bootstrap::run_node("0.0.0.0")
        );
        let out = hubs
            .boxd
            .exec(&id, &command, None, Duration::from_secs(14))
            .await
            .map_err(|_| Error::Fleet)?;
        if !out.success() {
            return Err(Error::Fleet);
        }
        let vm = running(hubs, slot, &id).await?;
        let receipt = bootstrap::claim(hubs, &vm, &id, &image.build, owner, &url).await?;
        hubs.boxd
            .retain_claimed(&id)
            .await
            .map_err(|_| Error::Fleet)?;
        Ok(receipt)
    }
    .await;
    if result.is_err() && hubs.boxd.destroy(&id).await.is_err() {
        tracing::warn!("unclaimed image instance needs reconciliation");
    }
    result
}

async fn running(hubs: &CloudHubs, slot: &NewHubVm, id: &str) -> Result<Vm, Error> {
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
    Err(Error::Fleet)
}

#[cfg(test)]
mod tests;
