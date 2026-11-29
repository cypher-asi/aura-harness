//! `aura cloud queue-bench` from the hub: the provider, the sizes boxd
//! allows, the repository's token secret, then [`super::run_bench`].

use std::sync::Arc;

use aura_config::{CloudConfig, MachineSize};

use super::{check_script, run_bench, setup_script, BenchPlan, BenchReport};
use crate::cost::CostModel;
use crate::error::{CloudError, CloudResult};
use crate::github::{RepoRef, RepoTokens};
use crate::provider::VmProvider;
use crate::repos::RepoSync;

/// What the command was asked for.
#[derive(Debug, Clone)]
pub struct BenchRequest {
    /// The repository, `owner/name` or its URL
    pub repo: String,
    /// The sizes; empty = every size the org may ask for
    pub sizes: Vec<MachineSize>,
    /// This install's id, labelled on the machines
    pub install: String,
}

/// Benchmark `request` on boxd with `config`'s credential.
///
/// # Errors
/// No boxd credential, the repository can't be named, or boxd can't be
/// asked for the org's sizes. A size that fails is a row of the report.
pub async fn bench_on_boxd(
    config: &CloudConfig,
    request: &BenchRequest,
) -> CloudResult<BenchReport> {
    let provider: Arc<dyn VmProvider> = Arc::new(crate::BoxdProvider::from_config(config)?);
    let tokens: Option<Arc<dyn RepoTokens>> = match config.github_app.clone() {
        Some(app) => Some(Arc::new(
            crate::github::GithubApp::new(app)
                .map_err(|e| CloudError::Auth(format!("GitHub App: {e}")))?,
        )),
        None => None,
    };
    let repos = RepoSync::new(Arc::clone(&provider), tokens, request.install.clone());
    let plan = plan_for(provider.as_ref(), &repos, config, request).await?;
    Ok(run_bench(provider.as_ref(), &plan).await)
}

/// The plan for `request`: the sizes asked for, else every one the org
/// may ask for; the repository's token as its boxd secret when a GitHub
/// App is set up, else an anonymous clone.
///
/// # Errors
/// The repository can't be named, or boxd refuses a call.
pub async fn plan_for(
    provider: &dyn VmProvider,
    repos: &RepoSync,
    config: &CloudConfig,
    request: &BenchRequest,
) -> CloudResult<BenchPlan> {
    let repo = RepoRef::from_remote(&request.repo)
        .or_else(|| RepoRef::from_remote(&format!("https://github.com/{}", request.repo)))
        .ok_or_else(|| CloudError::Auth(format!("not a GitHub repository: {}", request.repo)))?;
    let sizes = if request.sizes.is_empty() {
        provider.machine_sizes().await?.sizes
    } else {
        request.sizes.clone()
    };
    let (secrets, token_env) = if repos.configured() {
        let status = repos.ensure(&repo).await?;
        if !status.linked {
            tracing::warn!(repo = %repo.full_name(), "The GitHub App can't reach the repository; cloning without it");
        }
        (vec![status.secret.clone()], Some(status.secret))
    } else {
        (Vec::new(), None)
    };
    Ok(BenchPlan {
        sizes,
        install: request.install.clone(),
        setup: setup_script(&repo.https_url(), token_env.as_deref()),
        check: check_script(),
        secrets,
        rates: CostModel::from_config(config).rates().clone(),
        nonce: format!("{:x}", chrono::Utc::now().timestamp() % 0x10_0000),
    })
}
