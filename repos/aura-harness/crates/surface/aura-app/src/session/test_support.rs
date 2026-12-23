//! A disposable fleet for a single integration-test session. Never selected by
//! profile data or environment variables. Only the event loop inherits it.
use aura_engine_cloud::VmProvider;
use std::sync::Arc;

tokio::task_local! {
    static FLEET: Arc<dyn VmProvider>;
}

pub(crate) fn fleet() -> Option<Arc<dyn VmProvider>> {
    FLEET.try_with(Arc::clone).ok()
}

pub(super) async fn run<F: std::future::Future>(
    provider: Option<Arc<dyn VmProvider>>,
    task: F,
) -> F::Output {
    match provider {
        Some(provider) => FLEET.scope(provider, task).await,
        None => task.await,
    }
}

/// Start the ordinary desktop session against an isolated VM provider.
///
/// # Errors
/// As for [`super::start`].
pub async fn start_with_fleet(
    args: &super::SessionOptions,
    provider: Arc<dyn VmProvider>,
) -> anyhow::Result<super::UiSession> {
    FLEET.scope(provider, super::start(args, None)).await
}
