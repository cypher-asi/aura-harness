//! A cancellation must match the reservation before either provider lookup.
//! `current` rechecks the labels with the immutable ID used for mutation.
use super::*;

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
    diagnostic.stage = "current_instance";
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
            diagnostic.stage = "reservation_release";
            hubs.makings.release_vm(tenant, generation).await?;
        }
    }
    Ok(empty)
}
