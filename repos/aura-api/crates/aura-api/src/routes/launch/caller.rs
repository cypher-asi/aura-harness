//! Who is launching: the ZID caller, their tenant, and whether they may
//! launch cloud VMs, read as `phases::authorize` decides on it.

use crate::auth::Caller as ZidCaller;
use crate::cloud_hubs::CloudHubs;
use crate::state::AppState;
use aura_db::Tenant;
use aura_launch::phases::{Access, Caller};

/// The launch caller for `caller` of `tenant`.
pub(super) async fn caller(
    state: &AppState,
    hubs: &CloudHubs,
    caller: &ZidCaller,
    tenant: Tenant,
) -> Caller {
    let (machine_base, owner) = crate::routes::fleet::vms::account_names(caller.user.as_str());
    Caller {
        fresh: caller.is_fresh(),
        access: access(state, hubs, caller, tenant).await,
        user: tenant.user_id.to_string(),
        owner,
        machine_base,
    }
}

/// The operators' VM allowlist, else the writer check of the linked
/// GitHub project, as the old path decides.
async fn access(state: &AppState, hubs: &CloudHubs, caller: &ZidCaller, tenant: Tenant) -> Access {
    if hubs.vm_accounts.contains(caller.user.as_str()) {
        return Access::Allowlisted;
    }
    let link = match state.github_links.get(tenant).await {
        Ok(Some(link)) => link,
        Ok(None) => return Access::NoGithubLink,
        Err(_) => return Access::GithubUnreachable,
    };
    let Some(github) = state.github.as_ref() else {
        return Access::GithubUnreachable;
    };
    match github.project_writer(&link).await {
        Ok(true) => Access::Writer,
        Ok(false) => Access::NotWriter,
        Err(_) => Access::GithubUnreachable,
    }
}
