//! Compatibility requests use the same account machine as /vms. Historical
//! database bindings are read-only ownership records, not launch permissions.
use super::{
    catalog, managed, vms, Action, AppState, Caller, CloudHubs, Error, Labels, Request, Slots,
    LABEL_ROLE,
};
use aura_db::{Tenant, TenantTx};

fn name(install: &str, agent: &str) -> String {
    let hash = blake3::hash(agent.as_bytes()).to_hex();
    format!("aura-agent-{install}-{}", &hash[..32])
}

pub(super) fn install(machine: &str, agent: &str) -> Result<String, Error> {
    let (install, _) = machine
        .strip_prefix("aura-agent-")
        .and_then(|rest| rest.split_once('-'))
        .ok_or(Error::Fleet)?;
    if install.len() != 12
        || !install.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
        || !crate::config::is_sha256(agent)
        || machine != name(install, agent)
    {
        return Err(Error::Fleet);
    }
    Ok(install.into())
}

pub(super) async fn slots(
    state: &AppState,
    hubs: &CloudHubs,
    caller: &Caller,
    tenant: Tenant,
    request: &Request,
) -> Result<Slots, Error> {
    let subject = caller.user.as_str();
    let mut slots = Slots::new();
    if let Some(db) = &state.runner_pool {
        let mut tx = TenantTx::begin(db, tenant).await?;
        let owner = blake3::hash(format!("aura-owner:zid:{subject}").as_bytes()).to_hex();
        for row in aura_db::agent_bindings(&mut tx).await? {
            if install(&row.machine, &row.agent)? != row.install
                || !crate::config::is_sha256(&row.digest)
            {
                return Err(Error::Fleet);
            }
            let labels = Labels::from([
                (LABEL_ROLE.into(), "agent".into()),
                ("aura.owner".into(), owner[..8].into()),
                ("aura.install".into(), row.install),
                ("aura.agent".into(), row.agent),
                ("aura.release".into(), row.digest),
            ]);
            slots.insert(row.machine, labels);
        }
    }
    if slots.contains_key(&request.name) {
        if request.action == Action::Wake {
            vms::writer(state, tenant).await?;
        }
        return Ok(slots);
    }
    if hubs.slots.is_some() {
        if let Ok((registered, _)) = catalog::enrollment(hubs, subject) {
            for (name, labels) in registered {
                if !labels.get(LABEL_ROLE).is_some_and(|r| r == "agent")
                    && !name.starts_with("aura-vm-")
                    && !name.starts_with("aura-agent-")
                {
                    slots.insert(name, labels);
                }
            }
        }
    } else if request.action == Action::List {
        append_runners(state, hubs, subject, tenant, &mut slots).await?;
    }
    Ok(slots)
}

async fn append_runners(
    state: &AppState,
    hubs: &CloudHubs,
    subject: &str,
    tenant: Tenant,
    slots: &mut Slots,
) -> Result<(), Error> {
    let Some(db) = &state.runner_pool else {
        return Ok(());
    };
    let Some(link) = state.github_links.get(tenant).await? else {
        return Ok(());
    };
    // A missing or inconsistent runner policy grants no visibility, but
    // cannot revoke access to the account's own agents.
    if let Ok(policy) = catalog::for_pool(state, hubs, subject, tenant, link.github_user_id).await {
        managed::pool::append_inventory(db, tenant, &link, &policy, slots).await?;
    }
    Ok(())
}

// Static agents predate database bindings. Their server-stamped tenant and
// role allow inspection and cleanup only, never launching an unverified build.
pub(super) fn retired(vm: &super::Vm, user: &str) -> bool {
    vm.isolated
        && !vm.shared
        && !vm.name.starts_with("aura-agent-")
        && !vm.name.starts_with("aura-vm-")
        && vm.labels.get(super::LABEL_USER).is_some_and(|u| u == user)
        && vm
            .labels
            .get("aura.managed")
            .is_some_and(|m| m == "fleet-v1")
        && vm
            .labels
            .get(LABEL_ROLE)
            .is_some_and(|role| role == "agent")
        && !vm.labels.contains_key(managed::ROLLOUT)
}

pub(super) async fn cleanup(
    hubs: &CloudHubs,
    action: Action,
    name: &str,
    user: &str,
) -> Result<Labels, Error> {
    if !matches!(action, Action::Get | Action::Hibernate | Action::Destroy)
        || !super::is_machine_name(name)
    {
        return Err(Error::Fleet);
    }
    let machines = hubs
        .boxd
        .list(&[
            (super::LABEL_USER, user),
            ("aura.managed", "fleet-v1"),
            (LABEL_ROLE, "agent"),
        ])
        .await
        .map_err(|_| Error::Fleet)?;
    machines
        .into_iter()
        .find(|vm| vm.name == name && retired(vm, user))
        .map(|vm| vm.labels)
        .ok_or(Error::Fleet)
}
