//! Who is launching: the account or its cloud hub, their tenant, and
//! whether they may launch cloud VMs, as `phases::authorize` decides.

use crate::cloud_hubs::CloudHubs;
use crate::routes::agent_caller::AgentCaller;
use crate::state::AppState;
use aura_db::Tenant;
use aura_launch::phases::{Access, Caller};

/// The launch caller for `caller` of `tenant`.
pub(super) async fn caller(
    state: &AppState,
    hubs: &CloudHubs,
    caller: &AgentCaller,
    tenant: Tenant,
) -> Caller {
    let (machine_base, owner) = crate::routes::fleet::vms::account_names(caller.user.as_str());
    Caller {
        fresh: caller.fresh,
        access: access(state, hubs, tenant).await,
        user: tenant.user_id.to_string(),
        owner,
        machine_base,
    }
}

/// A cloud VM grant (any `vm_slot_grants` row, written only by an
/// operator), else the writer check of the linked GitHub project, as the
/// old path decides. A grant is spend authority, never a number of
/// machines. A signed-in account alone is not spend authority: without
/// this any new sign-up could start a VM.
async fn access(state: &AppState, hubs: &CloudHubs, tenant: Tenant) -> Access {
    match hubs.makings.vm_grants(tenant).await {
        Ok(grants) if !grants.is_empty() => return Access::Granted,
        Ok(_) => {}
        Err(_) => return Access::Unavailable,
    }
    let link = match state.github_links.get(tenant).await {
        Ok(Some(link)) => link,
        Ok(None) => return Access::NoGithubLink,
        Err(_) => return Access::Unavailable,
    };
    let Some(github) = state.github.as_ref() else {
        return Access::Unavailable;
    };
    match github.project_writer(&link).await {
        Ok(true) => Access::Writer,
        Ok(false) => Access::NotWriter,
        Err(_) => Access::Unavailable,
    }
}
