//! The cloud build cache a runner's node publishes and serves
//! (`aura_engine_cloud::build_cache`, `docs/merge-queue-runner.md` §3,
//! "Cloud build cache").
//!
//! While the node hosts a merge queue runner, or the hub made its machine
//! the build provider (`build_cache::provider`, a spec file under
//! `/home/boxd/aura-builds`), [`publish_builds`] ticks
//! the cache's publisher: after each landing it builds the target's tip
//! at low priority and keeps it, keyed by build id. A new machine of the
//! same install fetches its build with `GET /v1/builds/:build/packed`
//! instead of an upload from the user's computer.
//!
//! ## Invariants
//!
//! - The route opens with the hub's node token, or with the build's own
//!   capability ([`opens_build`]), which opens that build alone and no
//!   other route: a member machine never holds a node token of the
//!   runner, nor anything that publishes.
//! - Only a build the index names is served, read from the cache's
//!   folder by its checked id, never a path from the request.
//! - Serving a build marks it used, so pruning keeps what machines fetch.

use aura_engine_cloud::build_cache::jail::Jail;
use aura_engine_cloud::build_cache::publish::{Publisher, Tick, PUBLISH_EVERY};
use aura_engine_cloud::build_cache::{is_build_id, opens, provider, CacheStore};
use aura_exec_merge_queue::runner::RunnerSpec;
use axum::body::Body;
use axum::http::{HeaderMap, Method};

use super::*;

/// The cache this node serves, once its publisher opened it.
pub(in crate::gateway) type BuildCacheSlot = Arc<RwLock<Option<Arc<CacheStore>>>>;

/// How long after the node starts the publisher first looks.
const FIRST_LOOK: Duration = Duration::from_secs(5);

/// The build id a request for `path` asks for, when it is a packed
/// build's route: `/v1/builds/<build>/packed`.
fn requested_build(path: &str) -> Option<&str> {
    let build = path.strip_prefix("/v1/builds/")?.strip_suffix("/packed")?;
    is_build_id(build).then_some(build)
}

/// Whether a request is a `GET` of a packed build that carries that
/// build's capability as its bearer.
pub(in crate::gateway) fn opens_build(
    state: &RouterState,
    method: &Method,
    path: &str,
    headers: &HeaderMap,
) -> bool {
    if method != Method::GET {
        return false;
    }
    let Some(build) = requested_build(path) else {
        return false;
    };
    let Some(store) = serving(state) else {
        return false;
    };
    let bearer = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    bearer.is_some_and(|bearer| opens(store.key(), build, bearer))
}

/// The cache this node serves, if any.
fn serving(state: &RouterState) -> Option<Arc<CacheStore>> {
    state
        .builds
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// `GET /v1/builds/:build/packed`: the build, gzipped; `404` when the
/// cache doesn't hold it.
pub(in crate::gateway) async fn builds_packed_handler(
    State(state): State<RouterState>,
    AxumPath(build): AxumPath<String>,
) -> Result<Response, (StatusCode, String)> {
    let missing = || (StatusCode::NOT_FOUND, format!("no cached build {build}"));
    if !state.cloud.enabled() || !is_build_id(&build) {
        return Err(missing());
    }
    let store = serving(&state).ok_or_else(missing)?;
    let reading = Arc::clone(&store);
    let wanted = build.clone();
    // A build a hub pushed is taken in on its first request
    // (`build_cache::intake`); the node stays the cache's only writer.
    let record = tokio::task::spawn_blocking(move || {
        reading
            .take_pushed(&wanted, aura_core_types::time::now_ms())
            .map_err(
                |err| tracing::warn!(build = %wanted, error = %err, "refused a pushed aura build"),
            )
            .ok()
            .flatten()
    })
    .await
    .ok()
    .flatten()
    .ok_or_else(missing)?;
    let file = tokio::fs::File::open(store.packed_path(&record.build))
        .await
        .map_err(|_| missing())?;
    let touching = Arc::clone(&store);
    tokio::task::spawn_blocking(move || {
        if let Err(err) = touching.touch(&record.build, aura_core_types::time::now_ms()) {
            tracing::warn!(error = %err, "could not mark a cached build used");
        }
    });
    let len = file.metadata().await.map_err(|_| missing())?.len();
    let body = Body::from_stream(tokio_util::io::ReaderStream::new(file));
    Response::builder()
        .header(axum::http::header::CONTENT_TYPE, "application/gzip")
        .header(axum::http::header::CONTENT_LENGTH, len)
        .body(body)
        .map_err(|err| (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))
}

/// Tick the cache's publisher every [`PUBLISH_EVERY`] while this node
/// hosts a runner, until the process ends.
pub(in crate::gateway) async fn publish_builds(state: RouterState) {
    tokio::time::sleep(FIRST_LOOK).await;
    let mut publisher: Option<Arc<Publisher>> = None;
    loop {
        if let Some(wanted) = wanted_publisher(&state).await {
            let current = publisher.as_ref().map(|p| (p.spec(), p.is_provider()));
            if current != Some((&wanted.spec, wanted.provider)) {
                publisher = open_publisher(&state, wanted).await;
            }
            if let Some(publisher) = &publisher {
                if let Tick::Failed(why) = publisher.tick().await {
                    tracing::debug!(%why, "the cloud build cache's tick failed");
                }
            }
        }
        tokio::time::sleep(PUBLISH_EVERY).await;
    }
}

/// Which publisher the node should run.
struct Wanted {
    spec: RunnerSpec,
    /// A build provider's (`build_cache::provider`), not a runner's
    provider: bool,
}

/// The runner this node hosts, else the build provider whose spec the
/// hub wrote on this machine; `None` when neither.
async fn wanted_publisher(state: &RouterState) -> Option<Wanted> {
    if let Some(spec) = hosted_spec(state) {
        return Some(Wanted {
            spec,
            provider: false,
        });
    }
    let read = tokio::task::spawn_blocking(|| {
        provider::read_spec(
            &provider::spec_path(),
            std::path::Path::new(provider::PROVIDER_HOME),
        )
    });
    let spec = read.await.ok().flatten()?;
    Some(Wanted {
        spec,
        provider: true,
    })
}

/// The spec of the runner this node hosts; `None` when it hosts none or
/// its slot is busy (a start or restart under way).
fn hosted_spec(state: &RouterState) -> Option<RunnerSpec> {
    let slot = state.queue.try_lock().ok()?;
    slot.as_ref().map(|runner| runner.spec().clone())
}

/// The publisher `wanted` names, its cache served from now on.
async fn open_publisher(state: &RouterState, wanted: Wanted) -> Option<Arc<Publisher>> {
    let Wanted { spec, provider } = wanted;
    let opened = tokio::task::spawn_blocking(move || {
        if provider {
            Publisher::provider(spec, Jail::system())
        } else {
            Publisher::open(spec, Jail::system())
        }
    })
    .await;
    match opened {
        Ok(Ok(publisher)) => {
            *state.builds.write().unwrap_or_else(PoisonError::into_inner) = Some(publisher.store());
            Some(Arc::new(publisher))
        }
        Ok(Err(err)) => {
            tracing::warn!(error = %err, "could not open the cloud build cache");
            None
        }
        Err(err) => {
            tracing::warn!(error = %err, "could not open the cloud build cache");
            None
        }
    }
}

/// Serve `store` (tests).
#[cfg(test)]
pub(in crate::gateway) fn serve(state: &RouterState, store: Arc<CacheStore>) {
    *state.builds.write().unwrap_or_else(PoisonError::into_inner) = Some(store);
}

#[cfg(test)]
mod tests {
    use super::requested_build;

    #[test]
    fn only_a_packed_builds_route_names_a_build() {
        assert_eq!(
            requested_build("/v1/builds/0123456789abcdef/packed"),
            Some("0123456789abcdef")
        );
        assert_eq!(requested_build("/v1/builds/../../packed"), None);
        assert_eq!(requested_build("/v1/builds/0123456789abcdef"), None);
        assert_eq!(requested_build("/v1/queue/page"), None);
    }
}
