//! A managed agent starts empty. Seed committed history over authenticated
//! node HTTP, not the desktop's provider, secrets, build or snapshot paths.
use super::*;
use crate::delta::HistoryBundle;
use crate::managed::model::{check_plan_binding, plan_for};
use aura_config::BoxdToken;
use aura_core_types::AgentId;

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
    report_route(request.model.as_deref(), boot).await?;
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
            model: request.model.clone(),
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

/// Report the selected route, not a claim that the node has signed in.
async fn report_route(model: Option<&str>, boot: &BootReporter) -> CloudResult<()> {
    let Some(model) = model else {
        boot.skip(BootStage::Plans, "no model specified");
        return Ok(());
    };
    boot.run(BootStage::Plans, async {
        if model.trim().is_empty() {
            return Err(CloudError::Auth(
                "The selected model cannot run on this managed machine. Link its plan \
                 (`/login chatgpt` or `/login claude`) or choose a cloud model with `/model`."
                    .into(),
            ));
        }
        let route = match plan_for(model)? {
            Some(provider) => format!("{} plan", provider.label()),
            None => "Gateway".to_owned(),
        };
        boot.fact("plans", format!("{route} selected for {model}"));
        Ok(())
    })
    .await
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
    /// Authorize one managed turn. A renewed plan needs no bearer on the
    /// node request; only a Gateway model gets a short-lived grant.
    ///
    /// # Errors
    /// If the agent has no matching managed machine or its route is unavailable.
    pub async fn managed_model_token(
        &self,
        agent: AgentId,
        model: &str,
    ) -> CloudResult<Option<BoxdToken>> {
        let provider = self
            .managed
            .as_ref()
            .ok_or_else(|| CloudError::Auth("Model grants require a managed fleet.".into()))?;
        let hex = agent.to_hex();
        let view = self.fleet.view(&hex).ok_or_else(|| CloudError::NotFound {
            what: "managed machine",
            name: hex.clone(),
        })?;
        let check_agent = |view: &MachineView| {
            if view.agent != hex || view.machine.labels.get(names::LABEL_AGENT) != Some(&hex) {
                return Err(CloudError::Auth(
                    "The managed machine is not bound to this agent. Restart placement.".into(),
                ));
            }
            Ok(())
        };
        check_agent(&view)?;
        let route = plan_for(model)?;
        // The model endpoint requires a running VM. Reject a mismatched
        // plan before waking, then authorize only the refreshed binding.
        let view = if view.state.is_asleep() {
            if let Some(kind) = route {
                check_plan_binding(&view.machine, kind)?;
            }
            let awake = self.fleet.ensure_awake(&hex).await?;
            check_agent(&awake)?;
            awake
        } else {
            view
        };
        match route {
            Some(kind) => {
                provider.renew(&view.machine, kind).await?;
                Ok(None)
            }
            None => provider.gateway(&view.machine).await.map(Some),
        }
    }

    pub(super) async fn seed_managed(
        &self,
        request: &PlaceRequest,
        view: &MachineView,
        bundle: HistoryBundle,
        branch: &str,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        boot.run(BootStage::SyncFiles, async {
            // The node receives a bundle, not a GitHub clone. Do not seed an
            // enrolled slot from an unverified local project. The API separately
            // checks the exact completed seed; this hub is not grant authority.
            if view.machine.labels.contains_key("aura.recovery") {
                let dir = request.project_dir.clone();
                let repo = tokio::task::spawn_blocking(move || delta::origin_url(&dir))
                    .await
                    .ok()
                    .flatten()
                    .as_deref()
                    .and_then(RepoRef::from_remote)
                    .ok_or_else(|| {
                        CloudError::Auth("Recovery requires a verified project".into())
                    })?;
                if !self.repo_sync().binding(&repo).await?.is_some_and(|b| {
                    b.id == 1_127_937_869 && b.canonical.full_name() == "cypher-asi/aura-harness"
                }) {
                    return Err(CloudError::Auth(
                        "Recovery project selection mismatch".into(),
                    ));
                }
            }
            let node = self.node(&view.agent)?;
            upload(&node, bundle, branch).await?;
            // The node runs the project's setup script on the checkout.
            setup::await_setup(&node, boot).await;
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

mod setup;
mod upload;
use upload::upload;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::tests::{project_repo, request_in, test_commit, test_git};
    use crate::{snapshots::AuraBinary, FakeProvider, VmProvider};
    use axum::{routing::post, Json, Router};
    use serde_json::json;
    use tokio::sync::mpsc::UnboundedReceiver;

    async fn managed_hub() -> (
        Arc<CloudHub>,
        UnboundedReceiver<(serde_json::Value, Option<crate::MachineStatus>)>,
        tokio::task::JoinHandle<()>,
        FakeProvider,
        tempfile::TempDir,
    ) {
        let fake = FakeProvider::new();
        crate::hub::tests::answer_claims(&fake, false);
        let observed = fake.clone();
        let (tx, calls) = tokio::sync::mpsc::unbounded_channel();
        let app = Router::new().route(
            "/v1/cloud/vms",
            post(move |Json(body): Json<serde_json::Value>| async move {
                let status = observed
                    .machine(body["name"].as_str().unwrap())
                    .map(|m| m.status);
                tx.send((body, status)).unwrap();
                Json(json!({"token": "only.gateway.grant", "expires_in": 600}))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let dir = tempfile::tempdir().unwrap();
        let store = aura_store_db::RocksStore::open(dir.path().join("db"), false).unwrap();
        let mut hub = CloudHub::new(
            aura_config::CloudConfig::defaults(),
            Arc::new(store),
            dir.path().join("cloud"),
            Arc::new(fake.clone()),
            AuraBinary::Installed,
        )
        .unwrap();
        let provider = crate::managed::runner_fixture(&dir, &origin);
        Arc::get_mut(&mut hub).unwrap().managed = Some(Arc::new(provider));
        (hub, calls, server, fake, dir)
    }

    async fn adopt_sleeping(
        hub: &CloudHub,
        fake: &FakeProvider,
        agent: AgentId,
        agents: impl IntoIterator<Item = AgentId>,
    ) {
        let mut spec = crate::NewMachine::named("aura-vm-test");
        spec.labels
            .insert(names::LABEL_AGENT.into(), agent.to_hex());
        spec.labels.insert("aura.generation".into(), "a".repeat(64));
        fake.create(&spec, &MachineOrigin::Fresh).await.unwrap();
        fake.hibernate(&spec.name).await.unwrap();
        for id in agents {
            hub.fleet
                .adopt(&id.to_hex(), "0://a", "p", &spec.name, ("", vec![]), None)
                .await
                .unwrap();
        }
    }

    #[tokio::test]
    async fn failed_wake_prevents_a_model_grant() {
        let (hub, calls, server, fake, _dir) = managed_hub().await;
        let agent = AgentId::new([1; 32]);
        adopt_sleeping(&hub, &fake, agent, [agent]).await;
        fake.destroy("aura-vm-test").await.unwrap();
        assert!(hub
            .managed_model_token(agent, "aura-claude-opus-4-7")
            .await
            .is_err());
        assert_eq!(fake.calls_matching("Wake(").len(), 1);
        assert!(calls.is_empty());
        server.abort();
    }

    #[tokio::test]
    async fn managed_grant_requires_the_bound_agent_and_an_explicit_gateway_route() {
        let (hub, mut calls, server, fake, _dir) = managed_hub().await;
        let agent = AgentId::new([1; 32]);
        let other = AgentId::new([2; 32]);
        let gateway = "aura-claude-opus-4-7";
        assert!(hub.managed_model_token(agent, gateway).await.is_err());
        adopt_sleeping(&hub, &fake, agent, [agent, other]).await;
        assert!(hub.managed_model_token(other, gateway).await.is_err());
        for model in ["gate", "claude/claude-opus-4-7", "chatgpt/gpt-5"] {
            assert!(hub.managed_model_token(agent, model).await.is_err());
        }
        assert!(calls.is_empty());
        assert!(fake.calls_matching("Wake(").is_empty());
        let token = hub
            .managed_model_token(agent, gateway)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(token.expose(), "only.gateway.grant");
        let (call, status) = calls.try_recv().unwrap();
        assert_eq!(status, Some(crate::MachineStatus::Running));
        hub.managed_model_token(agent, gateway).await.unwrap();
        assert_eq!(fake.calls_matching("Wake(").len(), 1);
        assert_eq!(call["agent"], agent.to_hex());
        assert_eq!(call["route"], json!({"kind": "gateway"}));
        server.abort();
    }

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
        request.model = Some("chatgpt/gpt-6.3-astra".into());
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
        assert_eq!(p.model, request.model);
        assert_eq!(p.origin, MachineOrigin::Fresh);
        assert!(p.name.starts_with("aura-vm-"));
        assert!(p.secrets.is_empty() && p.plans.is_empty() && p.vault_env.is_empty());
        assert!(p.git.is_none() && p.repo_secret.is_none() && p.update_to.is_none());
    }

    #[tokio::test]
    async fn an_unresolved_model_fails_before_preparing_history() {
        let repo = tempfile::tempdir().unwrap();
        let mut request = request_in(repo.path());
        request.owner = aura_core_auth::Owner::Zid {
            user_id: "fixture".into(),
        };
        request.model = Some(String::new());
        let result = prepare(
            &request,
            &request.agent.to_hex(),
            &names::owner_tag(&request.owner),
            "0123456789ab",
            &BootReporter::none(),
        )
        .await;
        assert!(matches!(result, Err(CloudError::Auth(why))
            if why.contains("/login") && why.contains("/model")));
    }

    #[tokio::test]
    async fn boot_names_the_selected_model_route() {
        for (model, route) in [
            ("chatgpt/gpt-6.3-astra", "ChatGPT plan"),
            ("claude/claude-opus-4-7", "Claude plan"),
            ("aura-claude-opus-4-7", "Gateway"),
        ] {
            let (boot, mut events) = BootReporter::channel();
            report_route(Some(model), &boot).await.unwrap();
            assert!(std::iter::from_fn(|| events.try_recv().ok()).any(|event| {
                matches!(event, crate::BootEvent::Fact { key, value }
                    if key == "plans" && value.contains(route) && value.contains(model))
            }));
        }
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
