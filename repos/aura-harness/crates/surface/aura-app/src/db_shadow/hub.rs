//! The record copy of a cloud hub (`docs/cloud-isolation.md` I4): through
//! aura-api with the hub's own token ([`super::api_remote::ApiRemote`]),
//! never with a `DATABASE_URL`, which a cloud hub refuses to start with.
//!
//! A cloud hub copies in shadow mode only. Read and primary modes read
//! the copy back, which stays a laptop's until local hubs move to aura-api
//! too (`docs/cloud-isolation.md` I4, with P9); asked for, they run as
//! shadow and say so.

use super::api_remote::ApiRemote;
use super::{domains, Surroundings, EVERY, STOP};
use aura_db::{DbMode, Uuid};
use aura_hub_client::HubApi;
use aura_store_db::RocksStore;
use aura_store_shadow::ShadowSync;
use std::sync::Arc;
use tokio::sync::watch;

/// Why a cloud hub can't start with `database_url_set`, or `None`.
#[must_use]
pub(crate) fn refusal(database_url_set: bool) -> Option<&'static str> {
    database_url_set.then_some(
        "A cloud hub never holds DATABASE_URL: its record copy goes through aura-api. \
         Unset it (and DATABASE_URL_UNPOOLED) on the hub",
    )
}

/// Start copying `store` through `api`, as the cloud hub's own writer.
pub(super) fn start(store: &Arc<RocksStore>, around: &Surroundings<'_>, api: Arc<HubApi>) {
    let mode = match DbMode::from_env() {
        Ok(DbMode::Off) => return,
        Ok(mode) => mode,
        Err(why) => {
            tracing::warn!(%why, "The record copy is off");
            return;
        }
    };
    if mode != DbMode::Shadow {
        tracing::warn!(
            mode = mode.name(),
            "A cloud hub copies its record in shadow mode only; copying, reading locally"
        );
    }
    let Ok(writer) = Uuid::parse_str(&api.identity().hub_id) else {
        tracing::warn!("The hub's id is no UUID; its record copy is off");
        return;
    };
    let sync = ShadowSync::over(Arc::clone(store), Arc::new(ApiRemote::new(api)));
    let sync = match sync {
        Ok(sync) => sync
            .with_writer(writer)
            .with_domains(domains(store, around.data_dir, false)),
        Err(why) => {
            tracing::warn!(%why, "The record copy is off");
            return;
        }
    };
    let (stop, stopped) = watch::channel(false);
    if STOP.set(stop).is_err() {
        return;
    }
    tracing::info!("The record copy goes to aura-api as this hub");
    tokio::spawn(sync.run(EVERY, stopped));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cloud_hub_refuses_a_database_url() {
        assert!(refusal(true).is_some_and(|why| why.contains("DATABASE_URL")));
        assert_eq!(refusal(false), None);
    }
}
