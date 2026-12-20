//! A cancellation must match the reservation before either provider lookup.
//! `current` rechecks the labels with the immutable ID used for mutation.
use super::*;

pub(super) async fn authorize<'a>(
    state: &'a AppState,
    caller: &Caller,
    request: &Request,
    diagnostic: &mut Diagnostic,
) -> Result<(&'a CloudHubs, aura_db::Tenant), Error> {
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
    if matches!(
        request,
        Request::Bootstrap(_) | Request::Wake { .. } | Request::Model { .. }
    ) && !has_slot_grant(hubs, tenant, diagnostic).await?
    {
        // A tenant row alone is not spend authority: slot 0 needs no grant.
        // An operator's slot grant or project write access is.
        writer(state, tenant, diagnostic).await?;
    }
    Ok((hubs, tenant))
}

/// Whether an operator wrote a `vm_slot_grants` row for the tenant, which
/// authorizes account VMs without GitHub. Any row will do: grants are
/// spend authority, not a number of machines.
async fn has_slot_grant(
    hubs: &CloudHubs,
    tenant: aura_db::Tenant,
    diagnostic: &mut Diagnostic,
) -> Result<bool, Error> {
    diagnostic.stage = "grant_lookup";
    Ok(!hubs.makings.vm_grants(tenant).await?.is_empty())
}

pub(super) async fn rollback(
    hubs: &CloudHubs,
    tenant: aura_db::Tenant,
    id: &str,
    slot: &NewHubVm,
    owner: &str,
) -> &'static str {
    let destroyed = hubs.boxd.destroy(id).await;
    let removed = model::remove(hubs, owner, &slot.labels).await;
    if destroyed.is_err() {
        tracing::warn!(target: "aura_api::routes::fleet::vms", parent: None, "unclaimed image instance needs reconciliation");
        "destroy_uncertain"
    } else if removed.is_err() {
        "plan_cleanup_uncertain"
    } else if let Some(generation) = slot.labels.get(GENERATION) {
        // An ambiguous commit must not replace the launch error or trigger a retry.
        match hubs.makings.release_vm(tenant, generation).await {
            Ok(()) => "destroy_confirmed",
            Err(_) => "release_uncertain",
        }
    } else {
        "generation_missing"
    }
}

fn validate(action: &Request, account: &Account) -> Result<(), Error> {
    match action {
        Request::List { name } if name.is_empty() => (),
        Request::Cancel { name, generation }
            if name == &account.name
                && crate::config::is_sha256(generation)
                && account.generation.as_ref() == Some(generation) => {}
        Request::Get { name }
        | Request::Destroy { name }
        | Request::Wake { name }
        | Request::Hibernate { name }
            if name == &account.name => {}
        _ => return Err(Error::Fleet),
    }
    Ok(())
}

pub(super) async fn lifecycle(
    hubs: &CloudHubs,
    tenant: aura_db::Tenant,
    account: &Account,
    action: Request,
    diagnostic: &mut Diagnostic,
) -> Result<Value, Error> {
    diagnostic.stage = "lifecycle_name";
    validate(&action, account)?;
    let boxd = &hubs.boxd;
    let empty = json!({"machines":[]});
    diagnostic.stage = if matches!(action, Request::List { .. }) && account.generation.is_some() {
        // Even when current refuses stale labels, a reservation blocks placement.
        "reservation_occupied"
    } else {
        "current_instance"
    };
    let Some((vm, id)) = current(hubs, account).await? else {
        diagnostic.stage = "instance_missing";
        return if matches!(
            action,
            Request::Cancel { .. } | Request::Wake { .. } | Request::Hibernate { .. }
        ) {
            Err(Error::Fleet)
        } else {
            Ok(empty)
        };
    };
    diagnostic.stage = "lifecycle_operation";
    match action {
        Request::Get { .. } | Request::List { .. } => return Ok(json!({"machines":[view(&vm)]})),
        Request::Destroy { .. } | Request::Cancel { .. } => boxd.destroy(&id).await,
        Request::Hibernate { .. } => boxd.hibernate(&id).await,
        Request::Wake { .. } => boxd.start(&id).await,
        _ => return Err(Error::Fleet),
    }
    .map_err(|_| Error::Fleet)?;
    if matches!(action, Request::Destroy { .. } | Request::Cancel { .. }) {
        if let Some(generation) = &account.generation {
            diagnostic.stage = "plan_cleanup";
            model::remove(hubs, &account.owner, &vm.labels).await?;
            diagnostic.stage = "reservation_release";
            hubs.makings.release_vm(tenant, generation).await?;
        }
    }
    Ok(empty)
}

pub(super) async fn named(
    hubs: &CloudHubs,
    tenant: aura_db::Tenant,
    account: Account,
    action: Request,
    diagnostic: &mut Diagnostic,
) -> Result<Value, Error> {
    diagnostic.stage = "reservation_lookup";
    let (Request::Get { name }
    | Request::Destroy { name }
    | Request::Wake { name }
    | Request::Hibernate { name }
    | Request::Cancel { name, .. }) = &action
    else {
        return Err(Error::Fleet);
    };
    let account = account.target(hubs, tenant, name).await?;
    if account.generation.is_none() && !matches!(action, Request::Get { .. }) {
        return Err(Error::Fleet);
    }
    lifecycle(hubs, tenant, &account, action, diagnostic).await
}
