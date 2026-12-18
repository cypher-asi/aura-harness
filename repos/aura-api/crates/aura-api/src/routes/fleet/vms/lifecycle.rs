//! Lifecycle of an account's machines, legacy rows included. `current`
//! rechecks the labels with the immutable ID used for mutation.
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
    if matches!(request, Request::Wake { .. } | Request::Model { .. })
        && !hubs.vm_accounts.contains(caller.user.as_str())
    {
        // A tenant row alone is not spend authority. Existing project writers
        // retain access even when no independent VM policy is configured.
        writer(state, tenant, diagnostic).await?;
    }
    Ok((hubs, tenant))
}

fn validate(action: &Request, account: &Account) -> Result<(), Error> {
    match action {
        Request::List { name } if name.is_empty() => (),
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
    | Request::Hibernate { name }) = &action
    else {
        return Err(Error::Fleet);
    };
    let account = account.target(hubs, tenant, name).await?;
    if account.generation.is_none() && !matches!(action, Request::Get { .. }) {
        return Err(Error::Fleet);
    }
    lifecycle(hubs, tenant, &account, action, diagnostic).await
}
