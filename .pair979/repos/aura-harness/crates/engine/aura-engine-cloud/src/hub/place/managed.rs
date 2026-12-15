//! A managed agent starts empty. Seed committed history over authenticated
//! node HTTP, not the desktop's provider, secrets, build or snapshot paths.
use super::*;
use crate::delta::HistoryBundle;
use crate::hub::node_client::NodeClient;
use std::time::Duration;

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
        boot.run(BootStage::SyncFiles, async {
            let node = self.node(&view.agent)?;
            upload(&node, bundle, branch, Duration::from_secs(180)).await
        })
        .await?;
        boot.run(
            BootStage::ImportRecord,
            self.import_record(request, view, boot),
        )
        .await
    }
}

const UPLOAD_OP: &str = "initialize managed workspace";

// Never surface a reqwest error, response body, or echoed header: each can
// contain credentials or project data. The seed endpoint is single-use.
async fn upload(
    node: &NodeClient,
    bundle: HistoryBundle,
    branch: &str,
    timeout: Duration,
) -> CloudResult<()> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout)
        .build()
        .map_err(|_| node.fail(UPLOAD_OP, "HTTP client unavailable"))?;
    let response = client
        .post(format!("{}/v1/workspace/seed", node.base()))
        .bearer_auth(node.token().expose())
        .header("x-aura-commit", &bundle.commit)
        .header("x-aura-branch", branch)
        .body(bundle.bytes)
        .send()
        .await
        .map_err(|err| {
            let hint = if err.is_timeout() {
            "workspace upload timed out; check node connectivity and retry placement on a fresh slot"
        } else {
            "workspace upload failed; check node connectivity before retrying placement"
            };
            node.fail(UPLOAD_OP, hint)
        })?;
    confirm(node, &response, &bundle.commit)
}

fn confirm(node: &NodeClient, response: &reqwest::Response, commit: &str) -> CloudResult<()> {
    let status = response.status();
    if status != reqwest::StatusCode::NO_CONTENT {
        let hint = match status.as_u16() {
            401 | 403 => "check the node claim and its credentials",
            404 => "check that the node build supports managed workspace uploads",
            408 | 504 => {
                "upload timed out; check node connectivity and retry placement on a fresh slot"
            }
            409 => "check that the node workspace is empty and retry placement on a fresh slot",
            413 => "reduce the size of the bundled repository history",
            _ => "check node health and build compatibility before retrying placement",
        };
        return Err(node.fail(
            UPLOAD_OP,
            format!("workspace upload returned HTTP {}; {hint}", status.as_u16()),
        ));
    }
    if response
        .headers()
        .get("x-aura-commit")
        .and_then(|v| v.to_str().ok())
        != Some(commit)
    {
        return Err(node.fail(UPLOAD_OP, "node did not confirm the requested commit; check the node build and retry placement on a fresh slot"));
    }
    Ok(())
}

#[cfg(test)]
mod upload_tests;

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
    #[tokio::test]
    async fn unpublished_clean_member_skips_plans_and_snapshot_then_fails_repo() {
        use crate::{BootEvent, StageState};
        let repo = tempfile::tempdir().unwrap();
        project_repo(repo.path(), None);
        let mut request = request_in(repo.path());
        request.clean = true;
        request.owner = aura_core_auth::Owner::Zid {
            user_id: "fixture".into(),
        };
        let (boot, mut events) = BootReporter::channel();
        let result = prepare(
            &request,
            &request.agent.to_hex(),
            &names::owner_tag(&request.owner),
            "0123456789ab",
            &boot,
        )
        .await;
        assert!(
            matches!(result, Err(CloudError::Repo { message, .. }) if message.contains("publish the branch first"))
        );
        let stages: Vec<_> = std::iter::from_fn(|| events.try_recv().ok())
            .filter_map(|event| match event {
                BootEvent::Stage { stage, state } => Some((stage, state)),
                _ => None,
            })
            .collect();
        assert!(matches!(stages.as_slice(), [
            (BootStage::Plans, StageState::Skipped(_)),
            (BootStage::Snapshot, StageState::Skipped(_)),
            (BootStage::Repo, StageState::Started),
            (BootStage::Repo, StageState::Failed(message))
        ] if message.contains("publish the branch first")));
    }
}
