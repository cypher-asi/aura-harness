//! A build provider building what a hub asked for (`request.rs`): the
//! oldest pending request, one per tick, before the target's tip.

use super::super::jail::Lane;
use super::super::key::BuildKey;
use super::super::request::{BuildRequest, RequestOutcome};
use super::super::store::Provenance;
use super::super::{BuildOrigin, BuildRecord};
use super::build::Source;
use super::{Publisher, Tick};

impl Publisher {
    /// Build the oldest pending request, if any; what came of it.
    pub(super) async fn serve_request(&self) -> Option<Tick> {
        let store = self.store();
        let pending = tokio::task::spawn_blocking(move || store.pending_requests())
            .await
            .ok()?;
        let (id, request) = pending.into_iter().next()?;
        let key = &request.key;
        tracing::info!(%id, key = %key.shown(), dir = %key.dir, "building a requested cloud build");
        let _ = self.store.set_building(Some(&key.commit));
        let built = match self.known(key) {
            Some(record) => Ok(record),
            None => self.build_request(&id, &request).await,
        };
        let _ = self.store.set_building(None);
        let (outcome, tick) = match built {
            Ok(record) => (
                RequestOutcome::Built {
                    build: record.build.clone(),
                },
                Tick::Published(record),
            ),
            Err(why) => {
                tracing::warn!(%id, %why, "could not build a requested cloud build");
                (
                    RequestOutcome::Failed { why: why.clone() },
                    Tick::Failed(why),
                )
            }
        };
        let store = self.store();
        let finished =
            tokio::task::spawn_blocking(move || store.finish_request(&id, &outcome)).await;
        if !matches!(finished, Ok(Ok(()))) {
            tracing::warn!("could not record a build request's outcome");
        }
        Some(tick)
    }

    /// The build the cache already holds for `key`, attested.
    fn known(&self, key: &BuildKey) -> Option<BuildRecord> {
        self.store
            .attested()
            .by_key(&key.commit, key.delta.as_deref(), &key.dir)
            .cloned()
    }

    /// Build and keep request `id`: its commit from origin's branches or
    /// its bundle, its delta committed on top, in the requests' lane.
    async fn build_request(&self, id: &str, request: &BuildRequest) -> Result<BuildRecord, String> {
        let store = self.store();
        let (owned_id, owned) = (id.to_string(), request.clone());
        let (delta, bundle) = tokio::task::spawn_blocking(move || {
            let delta = store.request_delta(&owned_id, &owned)?;
            Ok::<_, String>((delta, store.request_bundle(&owned_id, &owned)))
        })
        .await
        .map_err(|e| e.to_string())??;
        let key = &request.key;
        let source = Source {
            commit: &key.commit,
            refspec: format!("+refs/remotes/{}/*:refs/remotes/runner/*", self.spec.remote),
            bundle: bundle.as_deref(),
            delta,
            dir: &key.dir,
            lane: Lane::Requests,
        };
        let built = self.build(source).await?;
        let provenance = Provenance {
            origin: BuildOrigin::Requested,
            delta: None,
            toolchain: built.toolchain,
        };
        match self
            .keep(
                &key.commit,
                key.delta.clone(),
                &key.dir,
                built.binary,
                provenance,
            )
            .await
        {
            Tick::Published(record) => Ok(record),
            Tick::Failed(why) => Err(why),
            Tick::Idle | Tick::NotPublished => Err("the build wasn't kept".to_string()),
        }
    }
}

#[cfg(test)]
#[path = "publish_request_tests.rs"]
mod tests;
