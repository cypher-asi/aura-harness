//! `GET /v1/workspace/branch-bundle?branch=aura/...`: one of the agent's
//! branches as a git bundle, for the hub to publish.
//!
//! A managed machine's workspace has no `origin` and no credential, so
//! `git_ship` there commits and pushes nothing. Its hub asks for the
//! shipped branch here, fetches the bundle into the project on the
//! user's computer and pushes it from there.
//!
//! # Invariants
//!
//! - Only an `aura/` branch is bundled, and only the commits past what
//!   the hub seeded ([`HUB_HEAD_REF`]): the hub has the rest.
//! - Nothing in the workspace changes: no ref, index or working tree
//!   file. The bundle is written beside them in the git dir and removed
//!   before the answer goes out.
//! - Git runs with no transport and no system or global configuration,
//!   and its error output is never returned.
//! - A bundle above [`BRANCH_BUNDLE_LIMIT`] is refused, not truncated.

use std::path::{Path, PathBuf};

use aura_engine_cloud::delta::{BRANCH_BUNDLE_LIMIT, BRANCH_COUNT_HEADER, BRANCH_TIP_HEADER};
use aura_engine_cloud::workspace::{is_branch_name, is_object_id, HUB_HEAD_REF};

use super::patch::workspace_git;
use super::{
    not_cloud, ApiResult, Deserialize, IntoResponse, Query, Response, RouterState, State,
    StatusCode, GIT_TIMEOUT,
};

#[derive(Deserialize)]
pub(in crate::gateway) struct BranchQuery {
    branch: String,
}

/// One branch, bundled.
struct Bundle {
    /// The commit the branch points at in the bundle.
    tip: String,
    /// How many commits it holds.
    commits: u64,
    bytes: Vec<u8>,
}

fn refused(status: StatusCode, why: &str) -> (StatusCode, String) {
    (status, why.to_string())
}

/// `git args` in `dir`; `None` when git ran and failed.
async fn git(dir: &Path, args: &[&str]) -> ApiResult<Option<String>> {
    let mut command = workspace_git(dir);
    command
        .kill_on_drop(true)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_ALLOW_PROTOCOL", "")
        .args(args)
        .stderr(std::process::Stdio::null());
    let output = tokio::time::timeout(GIT_TIMEOUT, command.output())
        .await
        .map_err(|_| refused(StatusCode::GATEWAY_TIMEOUT, "git timed out"))?
        .map_err(|_| refused(StatusCode::INTERNAL_SERVER_ERROR, "git could not run"))?;
    Ok(output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string()))
}

/// `git args` in `dir`, which must succeed.
async fn git_ok(dir: &Path, args: &[&str]) -> ApiResult<String> {
    let unreadable = || refused(StatusCode::CONFLICT, "the workspace could not be read");
    git(dir, args).await?.ok_or_else(unreadable)
}

/// How many commits `rev` has past what the hub seeded.
async fn commits_past_seed(dir: &Path, rev: &str) -> ApiResult<u64> {
    let counted = git_ok(dir, &["rev-list", "--count", rev, "--not", HUB_HEAD_REF]).await?;
    counted
        .parse()
        .map_err(|_| refused(StatusCode::CONFLICT, "the workspace could not be read"))
}

/// Bundle `refname`'s commits past the seed into `file` and read it back.
async fn bundle_into(dir: &Path, refname: &str, file: &Path) -> ApiResult<Bundle> {
    let path = file.to_string_lossy();
    let path: &str = path.as_ref();
    let create = [
        "bundle",
        "create",
        "-q",
        path,
        refname,
        "--not",
        HUB_HEAD_REF,
    ];
    git_ok(dir, &create).await?;
    let heads = git_ok(dir, &["bundle", "list-heads", path]).await?;
    let tip = heads
        .lines()
        .filter_map(|line| line.split_once(' '))
        .find_map(|(id, name)| (name == refname && is_object_id(id)).then(|| id.to_string()))
        .ok_or_else(|| refused(StatusCode::CONFLICT, "the workspace could not be read"))?;
    let size = tokio::fs::metadata(file)
        .await
        .map_err(|_| refused(StatusCode::INTERNAL_SERVER_ERROR, "the bundle is gone"))?
        .len();
    if size > BRANCH_BUNDLE_LIMIT {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            format!("the branch is {size} bytes as a bundle, above {BRANCH_BUNDLE_LIMIT}"),
        ));
    }
    let bytes = tokio::fs::read(file)
        .await
        .map_err(|_| refused(StatusCode::INTERNAL_SERVER_ERROR, "the bundle is gone"))?;
    // Counted at the bundle's own tip: the branch may have moved since.
    let commits = commits_past_seed(dir, &tip).await?;
    Ok(Bundle {
        tip,
        commits,
        bytes,
    })
}

/// `refname` of the workspace at `dir` as a bundle; `None` when it has
/// no commit past the seed.
async fn bundle(dir: &Path, refname: &str) -> ApiResult<Option<Bundle>> {
    for name in [refname, HUB_HEAD_REF] {
        let commit = format!("{name}^{{commit}}");
        if git(dir, &["rev-parse", "-q", "--verify", &commit])
            .await?
            .is_none()
        {
            let why = if name == refname {
                "the workspace has no such branch"
            } else {
                "the workspace does not say what the hub seeded"
            };
            return Err(refused(StatusCode::CONFLICT, why));
        }
    }
    if commits_past_seed(dir, refname).await? == 0 {
        return Ok(None);
    }
    let git_dir = PathBuf::from(git_ok(dir, &["rev-parse", "--absolute-git-dir"]).await?);
    let file = git_dir.join(format!(
        "aura-branch-{}.bundle",
        uuid::Uuid::new_v4().simple()
    ));
    let made = bundle_into(dir, refname, &file).await;
    // Whatever happened, the scratch file does not outlive the request.
    let _ = tokio::fs::remove_file(&file).await;
    made.map(Some)
}

/// `GET /v1/workspace/branch-bundle`: `branch`'s commits past what the
/// hub seeded, as a git bundle with its tip and commit count in headers;
/// `204` when there are none.
pub(in crate::gateway) async fn branch_bundle_handler(
    State(state): State<RouterState>,
    Query(query): Query<BranchQuery>,
) -> ApiResult<Response> {
    if !state.cloud.enabled() {
        return Err(not_cloud());
    }
    let branch = query.branch;
    if !branch.starts_with("aura/") || !is_branch_name(&branch) {
        return Err(refused(
            StatusCode::BAD_REQUEST,
            "not one of the agent's branches",
        ));
    }
    let dir = state
        .cloud
        .workspace()
        .ok_or_else(|| refused(StatusCode::CONFLICT, "AURA_WORKSPACE is not set"))?
        .to_path_buf();
    let Some(bundle) = bundle(&dir, &format!("refs/heads/{branch}")).await? else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    tracing::info!(%branch, tip = %bundle.tip, commits = bundle.commits, bytes = bundle.bytes.len(), "Bundled a branch for the hub");
    Ok((
        [
            ("content-type", "application/octet-stream".to_string()),
            (BRANCH_TIP_HEADER, bundle.tip),
            (BRANCH_COUNT_HEADER, bundle.commits.to_string()),
        ],
        bundle.bytes,
    )
        .into_response())
}

/// Managed workspaces have no remote. Return every branch not already
/// covered by the seed, refusing detached work that no bundle can carry.
pub(in crate::gateway) async fn recall_branches_handler(
    State(state): State<RouterState>,
) -> ApiResult<impl IntoResponse> {
    if !state.cloud.enabled() {
        return Err(not_cloud());
    }
    let dir = state
        .cloud
        .workspace()
        .ok_or_else(|| refused(StatusCode::CONFLICT, "missing workspace"))?;
    let detached = git_ok(
        dir,
        &[
            "rev-list",
            "-1",
            "HEAD",
            "--not",
            "--branches",
            HUB_HEAD_REF,
        ],
    )
    .await?;
    if !detached.is_empty() {
        return Err(refused(
            StatusCode::CONFLICT,
            "put detached commits on an agent branch before recalling",
        ));
    }
    let refs = git_ok(
        dir,
        &[
            "for-each-ref",
            "--count=257",
            "--format=%(refname:strip=2) %(objectname)",
            "--no-merged",
            HUB_HEAD_REF,
            "refs/heads/",
        ],
    )
    .await?;
    Ok(axum::Json(parse_branches(&refs)?))
}

fn parse_branches(refs: &str) -> ApiResult<Vec<(String, String)>> {
    let mut branches = Vec::new();
    for line in refs.lines() {
        let (branch, tip) = line
            .split_once(' ')
            .ok_or_else(|| refused(StatusCode::CONFLICT, "invalid branch record"))?;
        if branches.len() >= 256
            || !branch.starts_with("aura/")
            || !is_branch_name(branch)
            || !is_object_id(tip)
        {
            return Err(refused(
                StatusCode::CONFLICT,
                "not all branches can be copied",
            ));
        }
        branches.push((branch.to_owned(), tip.to_owned()));
    }
    Ok(branches)
}
