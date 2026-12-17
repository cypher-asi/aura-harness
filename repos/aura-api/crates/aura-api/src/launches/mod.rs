//! The launch record for aura-api: [`aura_launch::store::LaunchStore`] per
//! tenant, over Postgres ([`PgLaunches`], `vm_launches` and `account_vms`
//! in one transaction) or, in tests, over [`crate::cloud_hubs::Makings`]
//! ([`MakingsLaunches`]), so the old `/vms` path and the launch routes see
//! the same reservations either way.

mod memory;
mod pg;
mod row;

pub use memory::MakingsLaunches;
pub use pg::PgLaunches;

use aura_db::Tenant;
use aura_launch::store::LaunchStore;
use std::sync::Arc;

/// The launch store of each tenant.
pub trait LaunchStores: Send + Sync {
    fn for_tenant(&self, tenant: Tenant) -> Arc<dyn LaunchStore>;
}
