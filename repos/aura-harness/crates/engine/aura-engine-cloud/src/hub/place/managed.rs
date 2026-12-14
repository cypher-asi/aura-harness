//! A managed agent starts empty. Seed committed history over authenticated
//! node HTTP, not the desktop's provider, secrets, build or snapshot paths.
use super::*;
use crate::delta::HistoryBundle;

pub(super) async fn prepare(
    request: &PlaceRequest,
    hex: &str,
    owner: &str,
    _install: &str,
    boot: &BootReporter,
) -> CloudResult<Prepared> {
    if !matches!(request.owner, aura_core_auth::Owner::Zid { .. }) {
        return Err(CloudError::Auth(
            "A managed agent requires a ZID account".into(),
        ));
    }
    let branch = workspace::agent_branch(&request.name, request.code.as_deref(), hex);
    boot.fact("branch", branch.clone());
    boot.skip(
        BootStage::Plans,
        "managed nodes must have independent model access",
    );
    boot.skip(
        BootStage::Snapshot,
        "Aura API restores the verified main build; no project image",
    );
    let bundle = boot.run(BootStage::Repo, history(request)).await?;
    let hash = blake3::hash(format!("aura-owner:{}", request.owner).as_bytes()).to_hex();
    Ok(Prepared {
        branch,
        github: RepoShare::default(),
        base_commit: None,
        version: None,
        bundle: Some(bundle),
        provision: ProvisionRequest {
            agent: hex.into(),
            agent_zns: request.agent_zns.clone(),
            code: request.code.clone(),
            project: request.project_id.clone(),
            name: format!("aura-vm-{}", &hash[..32]),
            owner: owner.into(),
            origin: MachineOrigin::Fresh,
            seal: vec![],
            secrets: vec![],
            plans: vec![],
            vault_env: vec![],
            repo_secret: None,
            git: None,
            update_to: None,
        },
    })
}

async fn history(request: &PlaceRequest) -> CloudResult<HistoryBundle> {
    let dir = request.project_dir.clone();
    let clean = request.clean;
    let target = aura_exec_merge_queue::resolve_target(&dir).await;
    tokio::task::spawn_blocking(move || {
        if clean {
            let source = delta::build_source(&dir, &target)?;
            if source.upstream.is_none() && !source.start {
                return Err(CloudError::Repo {
                    project: dir,
                    message: "No published target for the cloud member; publish the branch first"
                        .into(),
                });
            }
            delta::bundle_source(&dir, &source)
        } else {
            delta::bundle_head(&dir)
        }
    })
    .await
    .map_err(|err| CloudError::io("prepare agent workspace", std::io::Error::other(err)))?
}

impl CloudHub {
    pub(super) async fn seed_managed(
        &self,
        request: &PlaceRequest,
        view: &MachineView,
        bundle: HistoryBundle,
        branch: &str,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        let node = self.node(&view.agent)?;
        boot.run(BootStage::SyncFiles, async {
            let op = "initialize managed workspace";
            let client = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(180))
                .build()
                .map_err(|_| node.fail(op, "HTTP client unavailable"))?;
            let response = client
                .post(format!("{}/v1/workspace/seed", node.base()))
                .bearer_auth(node.token().expose())
                .header("x-aura-commit", &bundle.commit)
                .header("x-aura-branch", branch)
                .body(bundle.bytes)
                .send()
                .await
                .map_err(|_| node.fail(op, "workspace upload failed"))?;
            if response.status() != reqwest::StatusCode::NO_CONTENT
                || response
                    .headers()
                    .get("x-aura-commit")
                    .and_then(|v| v.to_str().ok())
                    != Some(&bundle.commit)
            {
                return Err(node.fail(op, "node did not confirm the requested commit"));
            }
            Ok(())
        })
        .await?;
        boot.run(
            BootStage::ImportRecord,
            self.import_record(request, view, boot),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::tests::{project_repo, request_in, test_commit, test_git};

    #[tokio::test]
    async fn managed_member_uses_a_fresh_slot_and_only_the_published_target() {
        let root = tempfile::tempdir().unwrap();
        let origin = root.path().join("origin");
        let repo = root.path().join("project");
        project_repo(&origin, None);
        let published = test_git(&origin, &["rev-parse", "HEAD"]);
        project_repo(&repo, Some(origin.to_str().unwrap()));
        test_commit(&repo, "local", "unpublished");
        let mut request = request_in(&repo);
        request.clean = true;
        request.owner = aura_core_auth::Owner::Zid {
            user_id: "fixture".into(),
        };
        let hex = request.agent.to_hex();
        let owner = names::owner_tag(&request.owner);
        let prepared = prepare(
            &request,
            &hex,
            &owner,
            "0123456789ab",
            &BootReporter::none(),
        )
        .await
        .unwrap();
        assert_eq!(prepared.bundle.unwrap().commit, published);
        let p = prepared.provision;
        assert_eq!(p.origin, MachineOrigin::Fresh);
        assert!(p.name.starts_with("aura-vm-"));
        assert!(p.secrets.is_empty() && p.plans.is_empty() && p.vault_env.is_empty());
        assert!(p.git.is_none() && p.repo_secret.is_none() && p.update_to.is_none());
    }
}
