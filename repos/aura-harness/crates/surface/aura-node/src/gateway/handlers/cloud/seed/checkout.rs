use super::*;

pub(super) async fn checkout(dir: &Path, commit: &str, branch: &str) -> Result<()> {
    let conflict = |_| StatusCode::CONFLICT;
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
    let path = dir.join("aura-seed.bundle");
    git(dir, &["bundle", "unbundle", "aura-seed.bundle"]).await?;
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

async fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let mut cmd = super::super::patch::workspace_git(dir);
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
pub(in crate::gateway::handlers::cloud) mod tests {
    use super::*;

    pub(in crate::gateway::handlers::cloud) async fn committed_bundle(
    ) -> aura_engine_cloud::delta::HistoryBundle {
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
}
