//! A single authenticated, size-limited history transfer. Only the configured
//! empty workspace is eligible. No provider exec, remote URL or shell input.
use super::{RouterState, State, StatusCode, StreamExt, GIT_TIMEOUT};
use aura_engine_cloud::{delta::MAX_DELTA_BYTES, workspace};
use axum::{body::Body, http::HeaderMap, response::IntoResponse};
use std::path::Path;
use tokio::{fs, io::AsyncWriteExt};

pub(in crate::gateway) async fn workspace_seed_handler(
    State(state): State<RouterState>,
    headers: HeaderMap,
    body: Body,
) -> Result<impl IntoResponse, StatusCode> {
    if !state.cloud.enabled() {
        return Err(StatusCode::NOT_FOUND);
    }
    state.cloud.authorize(&headers, "/v1/workspace/seed")?;
    let dir = state.cloud.workspace().ok_or(StatusCode::CONFLICT)?;
    let field = |key: &str| {
        headers
            .get(key)
            .and_then(|v| v.to_str().ok())
            .ok_or(StatusCode::BAD_REQUEST)
    };
    let commit = field("x-aura-commit")?;
    let branch = field("x-aura-branch")?;
    tokio::time::timeout(
        std::time::Duration::from_secs(170),
        seed(dir, commit, branch, body),
    )
    .await
    .map_err(|_| StatusCode::REQUEST_TIMEOUT)??;
    Ok((
        StatusCode::NO_CONTENT,
        [("x-aura-commit", commit.to_owned())],
    ))
}

async fn seed(dir: &Path, commit: &str, branch: &str, body: Body) -> Result<(), StatusCode> {
    if !workspace::is_object_id(commit)
        || !branch.starts_with("aura/")
        || !workspace::is_branch_name(branch)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let conflict = |_| StatusCode::CONFLICT;
    if fs::read_dir(dir)
        .await
        .map_err(conflict)?
        .next_entry()
        .await
        .map_err(conflict)?
        .is_some()
    {
        return Err(StatusCode::CONFLICT);
    }
    // Also the single-writer gate. Never reopen a partial transfer.
    fs::create_dir(dir.join(".git")).await.map_err(conflict)?;
    let format = if commit.len() == 64 { "sha256" } else { "sha1" };
    git(
        dir,
        &[
            "init",
            "-q",
            "--template=",
            &format!("--object-format={format}"),
        ],
    )
    .await?;
    let path = dir.join(".git/aura-seed.bundle");
    receive(&path, body).await?;
    git(dir, &["bundle", "unbundle", ".git/aura-seed.bundle"]).await?;
    fs::remove_file(path).await.map_err(conflict)?;
    git(dir, &["checkout", "-q", "-b", branch, commit, "--"]).await?;
    if git(dir, &["rev-parse", "HEAD"]).await?.trim() != commit {
        return Err(StatusCode::CONFLICT);
    }
    for reference in [workspace::BASE_REF, workspace::HUB_HEAD_REF] {
        git(dir, &["update-ref", reference, commit]).await?;
    }
    Ok(())
}

async fn receive(path: &Path, body: Body) -> Result<(), StatusCode> {
    let failed = |_| StatusCode::INTERNAL_SERVER_ERROR;
    let mut file = fs::File::create_new(path).await.map_err(failed)?;
    let mut stream = body.into_data_stream();
    let mut remaining = MAX_DELTA_BYTES;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| StatusCode::BAD_REQUEST)?;
        remaining = remaining
            .checked_sub(chunk.len() as u64)
            .ok_or(StatusCode::PAYLOAD_TOO_LARGE)?;
        file.write_all(&chunk).await.map_err(failed)?;
    }
    file.flush().await.map_err(failed)
}

async fn git(dir: &Path, args: &[&str]) -> Result<String, StatusCode> {
    let mut cmd = super::patch::workspace_git(dir);
    cmd.kill_on_drop(true)
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_ALLOW_PROTOCOL", "")
        .args(args);
    let output = tokio::time::timeout(GIT_TIMEOUT, cmd.output())
        .await
        .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if !output.status.success() {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn committed_bundle() -> aura_engine_cloud::delta::HistoryBundle {
        let src = tempfile::tempdir().unwrap();
        let dir = src.path();
        git(dir, &["init", "-q"]).await.unwrap();
        fs::write(dir.join("tracked"), b"published").await.unwrap();
        git(dir, &["add", "tracked"]).await.unwrap();
        git(
            dir,
            &[
                "-c",
                "user.name=test",
                "-c",
                "user.email=a@b.test",
                "commit",
                "-qm",
                "base",
            ],
        )
        .await
        .unwrap();
        fs::write(dir.join("tracked"), b"local").await.unwrap();
        aura_engine_cloud::delta::bundle_head(dir).unwrap()
    }

    #[tokio::test]
    async fn managed_seed_is_pinned_and_never_overwrites_a_checkout() {
        let bundle = committed_bundle().await;
        let dest = tempfile::tempdir().unwrap();
        let path = dest.path();
        let branch = "aura/test-exp243";
        let run = || {
            seed(
                path,
                &bundle.commit,
                branch,
                Body::from(bundle.bytes.clone()),
            )
        };
        assert_eq!(
            seed(path, &bundle.commit, "main", Body::empty()).await,
            Err(StatusCode::BAD_REQUEST)
        );
        run().await.unwrap();
        assert_eq!(fs::read(path.join("tracked")).await.unwrap(), b"published");
        assert_eq!(
            git(path, &["branch", "--show-current"])
                .await
                .unwrap()
                .trim(),
            branch
        );
        assert_eq!(
            git(path, &["rev-parse", workspace::BASE_REF])
                .await
                .unwrap()
                .trim(),
            bundle.commit
        );
        assert_eq!(run().await, Err(StatusCode::CONFLICT));
    }
}
