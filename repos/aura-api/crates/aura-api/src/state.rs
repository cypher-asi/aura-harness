//! [`AppState`]: what every request handler shares.

use crate::accounts::Accounts;
use crate::auth::Authenticator;
use crate::blob::BlobStore;
use crate::cloud_hubs::CloudHubs;
use crate::devices::Devices;
use crate::github::{GithubLinks, GithubService};
use crate::hub_auth::{HubAuth, HubGrants};
use crate::hub_records::HubRecords;
use crate::hubs::Hubs;
use crate::notes::Notes;
use axum::extract::FromRef;
use std::sync::Arc;

/// The shared parts of the service, cheap to clone per request.
#[derive(Clone)]
pub struct AppState {
    /// Checks callers' sign-ins.
    pub authenticator: Arc<Authenticator>,
    /// The database requests.
    pub accounts: Arc<dyn Accounts>,
    /// The device relay (`crate::devices`).
    pub devices: Arc<dyn Devices>,
    /// Where each user's hub is (`crate::hubs`).
    pub hubs: Arc<dyn Hubs>,
    /// Hub grants, spent assertions and their audit rows
    /// (`crate::hub_auth::grants`).
    pub grants: Arc<dyn HubGrants>,
    /// aura-api's hub-token key and what hub checks share
    /// (`crate::hub_auth`).
    pub hub_auth: Arc<HubAuth>,
    /// Cloud hubs' record copies (`crate::hub_records`).
    pub records: Arc<dyn HubRecords>,
    /// Each user's synced Notes (`crate::notes`); their contents go to
    /// [`Self::uploads`]' store.
    pub notes: Arc<dyn Notes>,
    /// The private Blob store uploads go to; `None` without
    /// `BLOB_READ_WRITE_TOKEN`, and the uploads routes answer 503.
    pub uploads: Option<Arc<BlobStore>>,
    /// The largest file upload taken, and the most read back:
    /// [`crate::uploads::FILE_LIMIT`] for the server,
    /// [`crate::uploads::VERCEL_FILE_LIMIT`] as a Vercel Function.
    pub file_limit: usize,
    /// Making users' cloud hubs in Aura's boxd account; `None` without
    /// `BOXD_API_KEY`, and `/v1/hub/cloud` answers 503.
    pub cloud_hubs: Option<Arc<CloudHubs>>,
    /// Operator-approved capacity for managed queue candidates, never the incumbent.
    pub runner_pool: Option<aura_db::PgPool>,
    /// Absent until an atomic incumbent authority is available.
    pub runner: Option<Arc<crate::runner::Relay>>,
    /// Each user's linked GitHub account (`crate::github::links`).
    pub github_links: Arc<dyn GithubLinks>,
    /// Aura's GitHub App; `None` without the `AURA_API_GITHUB_*`
    /// variables, and the `/v1/github/*` routes answer 503
    /// `GITHUB_UNAVAILABLE`.
    pub github: Option<Arc<GithubService>>,
}

impl FromRef<AppState> for Arc<Authenticator> {
    fn from_ref(state: &AppState) -> Self {
        Arc::clone(&state.authenticator)
    }
}
