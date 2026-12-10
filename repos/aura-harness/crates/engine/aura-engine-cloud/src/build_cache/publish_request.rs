//! A build provider building what a hub asked for (`request.rs`): the
//! oldest pending request, one per tick, before the target's tip.

use std::path::Path;

use super::super::delta_apply;
use super::super::key::BuildKey;
use super::super::request::{BuildRequest, RequestOutcome};
use super::super::store::{Provenance, Published};
use super::super::{BuildOrigin, BuildRecord};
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

    /// The build the cache already holds for `key`.
    fn known(&self, key: &BuildKey) -> Option<BuildRecord> {
        self.store
            .index()
            .by_key(&key.commit, key.delta.as_deref(), &key.dir)
            .cloned()
    }

    /// Check out, apply the delta, build and keep request `id`.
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
        let src = self.checkout_any(&key.commit, bundle.as_deref()).await?;
        if let Some(bytes) = delta {
            let root = src.clone();
            tokio::task::spawn_blocking(move || {
                let changes = delta_apply::read(&bytes)?;
                delta_apply::apply(&root, &changes)
            })
            .await
            .map_err(|e| e.to_string())??;
        }
        let toolchain = toolchain_of(&src);
        let binary = self.run_script(&src, &key.dir, &key.commit).await?;
        let store = self.store();
        let provenance = Provenance {
            origin: BuildOrigin::Requested,
            delta: key.delta.clone(),
            toolchain,
        };
        let (commit, dir) = (key.commit.clone(), key.dir.clone());
        let kept = tokio::task::spawn_blocking(move || {
            store.publish_as(
                Published {
                    commit: &commit,
                    dir: &dir,
                    binary: &binary,
                    now_ms: aura_core_types::time::now_ms(),
                },
                provenance,
            )
        });
        kept.await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("keeping the build: {e}"))
    }
}

/// The first 16 hex of the blake3 of `src`'s `rust-toolchain.toml`.
fn toolchain_of(src: &Path) -> Option<String> {
    let bytes = std::fs::read(src.join("rust-toolchain.toml")).ok()?;
    Some(blake3::hash(&bytes).to_hex()[..16].to_string())
}

#[cfg(test)]
#[path = "publish_request_tests.rs"]
mod tests;
