//! A cloud node served in-process for the hub's tests: the real router
//! over a store of its own, claimed the way a machine's node is. Its
//! workspace is `ws` in its folder.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use aura_config::BoxdToken;
use aura_core_protocol::cloud::{NodeClaim, NodeClaimed};
use aura_engine_cloud::fake::ExecHandler;
use aura_engine_cloud::ExecOutput;
use aura_exec_tools::{ToolCatalog, ToolConfig};
use aura_model::{MockProvider, ModelProvider};
use aura_node::test_support::{create_router, RouterState, RouterStateConfig, Scheduler};
use aura_node::NodeConfig;
use aura_store_db::{RocksStore, Store};
use axum::response::IntoResponse;

use super::node_client::NodeClient;

/// The node id every test node is claimed as.
pub(crate) const NODE_ID: &str = "aura-test-0001";

/// One cloud node, serving on [`Self::base`].
pub(crate) struct TestNode {
    state: RouterState,
    /// Where the node's kernel writes.
    pub(crate) store: Arc<dyn Store>,
    /// `http://127.0.0.1:<port>`.
    pub(crate) base: String,
    /// Its skills, when it takes them ([`Self::serve_skilled`])
    pub(crate) skills: Option<Arc<std::sync::RwLock<aura_context_skills::SkillManager>>>,
    /// How many sockets asking to attach to a run it still refuses
    pub(crate) refused_attaches: Arc<AtomicUsize>,
}

impl TestNode {
    /// An unclaimed cloud node over a store in `dir`, its model always
    /// answering `reply`.
    pub(crate) async fn serve(dir: &Path, reply: &str) -> Self {
        Self::serve_slow(dir, reply, 0).await
    }

    /// [`Self::serve`], its model taking `latency_ms` over each answer.
    pub(crate) async fn serve_slow(dir: &Path, reply: &str, latency_ms: u64) -> Self {
        let model = MockProvider::simple_response(reply).with_latency(latency_ms);
        Self::serve_with(dir, Arc::new(model)).await
    }

    /// An unclaimed cloud node over a store in `dir`, its model being
    /// `provider`.
    pub(crate) async fn serve_with(
        dir: &Path,
        provider: Arc<dyn ModelProvider + Send + Sync>,
    ) -> Self {
        Self::serve_on(dir, provider, false, true).await
    }

    /// [`Self::serve_with`], as a node from before the replay marker:
    /// a socket attached to a run never hears where its replay ends
    /// ([`aura_core_protocol::PROGRESS_REPLAYED`]).
    pub(crate) async fn serve_unmarked(
        dir: &Path,
        provider: Arc<dyn ModelProvider + Send + Sync>,
    ) -> Self {
        Self::serve_on(dir, provider, false, false).await
    }

    /// [`Self::serve`] with skills: it takes the skills its hub sends, in
    /// `hub-skills` in its folder, as a node from this build does.
    pub(crate) async fn serve_skilled(dir: &Path, reply: &str) -> Self {
        let model = MockProvider::simple_response(reply);
        Self::serve_on(dir, Arc::new(model), true, true).await
    }

    async fn serve_on(
        dir: &Path,
        provider: Arc<dyn ModelProvider + Send + Sync>,
        skilled: bool,
        marks_replay: bool,
    ) -> Self {
        let rocks = Arc::new(RocksStore::open(dir.join("db"), false).expect("store"));
        let skill_manager = skilled.then(|| skill_manager(&rocks, dir));
        let store: Arc<dyn Store> = rocks;
        let scheduler = Arc::new(Scheduler::new(
            Arc::clone(&store),
            Arc::clone(&provider),
            Vec::new(),
            Vec::new(),
            dir.join("ws"),
            None,
        ));
        let state = RouterState::new(RouterStateConfig {
            store: Arc::clone(&store),
            scheduler,
            config: NodeConfig {
                cloud_node: true,
                data_dir: dir.to_path_buf(),
                workspace: Some(dir.join("ws")),
                ..NodeConfig::default()
            },
            provider,
            tool_config: ToolConfig::default(),
            catalog: Arc::new(ToolCatalog::new()),
            domain_api: None,
            automaton_controller: None,
            automaton_bridge: None,
            memory_manager: None,
            skill_manager: skill_manager.clone(),
            secrets_vault: None,
            process_store: None,
            trigger_registrar: None,
            router_url: None,
        });
        let refused_attaches = Arc::new(AtomicUsize::new(0));
        let router = node_router(&state, marks_replay, Arc::clone(&refused_attaches));
        let base = serve_router(router).await;
        Self {
            state,
            store,
            base,
            skills: skill_manager,
            refused_attaches,
        }
    }

    /// Claim it for a hub holding `token`.
    pub(crate) fn claim_for(&self, token: &str) -> NodeClaimed {
        aura_node::test_support::claim(
            &self.state,
            NodeClaim {
                vault_env: Vec::new(),
                node_id: NODE_ID.into(),
                node_token: token.into(),
                mesh_token: "mesh-token-for-tests-0123".into(),
                role: None,
                expires_in_secs: None,
                seal: Vec::new(),
                owner: None,
                plans: Vec::new(),
                git: None,
                public_url: None,
            },
            0,
        )
    }

    /// Apply `claim` as the node's claim socket does, answering `port`.
    pub(crate) fn apply(&self, claim: NodeClaim, port: u16) -> NodeClaimed {
        aura_node::test_support::claim(&self.state, claim, port)
    }

    /// A client of it holding `token`.
    pub(crate) fn client(&self, token: &str) -> NodeClient {
        NodeClient::new(NODE_ID, self.base.clone(), BoxdToken::new(token))
    }

    /// What fake boxd runs in the machine: `aura node claim --stdin`
    /// hands this node the claim on stdin, as its claim socket would;
    /// every other command succeeds and prints nothing.
    pub(crate) fn exec_handler(&self) -> ExecHandler {
        let state = self.state.clone();
        Arc::new(move |_machine, command, stdin| {
            let output = |exit_code, stdout: Vec<u8>| ExecOutput {
                exit_code,
                stdout,
                stderr: Vec::new(),
            };
            if !command.contains("node claim") {
                return output(0, Vec::new());
            }
            match stdin.and_then(|bytes| serde_json::from_slice::<NodeClaim>(bytes).ok()) {
                Some(claim) => {
                    let claimed = aura_node::test_support::claim(&state, claim, 0);
                    output(0, serde_json::to_vec(&claimed).unwrap_or_default())
                }
                None => output(2, Vec::new()),
            }
        })
    }

    /// [`Self::exec_handler`], its claim answered as a node from before
    /// the node protocol answers: without one.
    pub(crate) fn older_exec_handler(&self) -> ExecHandler {
        let current = self.exec_handler();
        Arc::new(move |machine, command, stdin| {
            let mut output = current(machine, command, stdin);
            if let Ok(serde_json::Value::Object(mut answer)) =
                serde_json::from_slice::<serde_json::Value>(&output.stdout)
            {
                answer.remove("protocol");
                output.stdout = serde_json::to_vec(&answer).unwrap_or_default();
            }
            output
        })
    }
}

/// The router of a node served from `state`: it refuses as many sockets
/// asking to attach to a run as `refusing` counts, and marks where a
/// replay ends only when it `marks_replay`.
fn node_router(
    state: &RouterState,
    marks_replay: bool,
    refusing: Arc<AtomicUsize>,
) -> axum::Router {
    let router = create_router(state.clone()).layer(axum::middleware::from_fn(
        move |request: axum::extract::Request, next: axum::middleware::Next| {
            let refusing = Arc::clone(&refusing);
            async move { refuse_attach(&refusing, request, next).await }
        },
    ));
    if marks_replay {
        router
    } else {
        router.layer(axum::middleware::map_request(unmark_replay))
    }
}

/// Serve `router` on a port of its own. Returns `http://127.0.0.1:<port>`.
async fn serve_router(router: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let app = router.into_make_service_with_connect_info::<std::net::SocketAddr>();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    base
}

/// Refuse `request`, a socket asking to attach to a run, while
/// `refusing` counts more to refuse; pass anything else to `next`.
async fn refuse_attach(
    refusing: &AtomicUsize,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let attaches = request.uri().path().starts_with("/stream/");
    let refused = attaches && take_one(refusing);
    if refused {
        return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    next.run(request).await
}

/// Take one from `count` unless it is zero; whether it took one.
/// (`fetch_update` is deprecated on new toolchains, and its successor
/// is newer than the MSRV.)
fn take_one(count: &AtomicUsize) -> bool {
    let mut left = count.load(Ordering::SeqCst);
    loop {
        let Some(next) = left.checked_sub(1) else {
            return false;
        };
        match count.compare_exchange(left, next, Ordering::SeqCst, Ordering::SeqCst) {
            Ok(_) => return true,
            Err(now) => left = now,
        }
    }
}

/// `request` without the query asking for the replay marker, as a node
/// from before it ignores it.
async fn unmark_replay(mut request: axum::extract::Request) -> axum::extract::Request {
    let marker = aura_core_protocol::MARK_REPLAY_QUERY;
    let asks = request
        .uri()
        .query()
        .is_some_and(|query| query.contains(marker));
    if asks {
        let path = request.uri().path().to_string();
        if let Ok(uri) = path.parse() {
            *request.uri_mut() = uri;
        }
    }
    request
}

/// A node's skill manager, finding only the skills its hub sends.
fn skill_manager(
    rocks: &RocksStore,
    dir: &Path,
) -> Arc<std::sync::RwLock<aura_context_skills::SkillManager>> {
    use aura_context_skills::{loader::SkillLoaderConfig, SkillInstallStore, SkillLoader};
    let loader = SkillLoader::new(SkillLoaderConfig {
        extra_dirs: vec![dir.join(aura_node::test_support::HUB_SKILLS_DIR)],
        ..SkillLoaderConfig::default()
    });
    let installs = Arc::new(SkillInstallStore::new(rocks.db_handle().clone()));
    Arc::new(std::sync::RwLock::new(
        aura_context_skills::SkillManager::with_install_store(loader, installs),
    ))
}
