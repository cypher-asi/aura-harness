//! In-process cloud node that stays alive across desktop restarts.

use std::{net::SocketAddr, path::Path, sync::Arc};

use aura_core_protocol::cloud::NodeClaim;
use aura_core_types::{AgentId, PromptPayload, TransactionType};
use aura_exec_tools::{ToolCatalog, ToolConfig};
use aura_model::{MockProvider, ModelProvider, ModelRequest, ModelResponse, ReasonerError};
use aura_node::test_support::{claim, create_router, RouterState, RouterStateConfig, Scheduler};
use aura_node::NodeConfig;
use aura_store_db::{RocksStore, Store};
use axum::extract::{MatchedPath, Request, State};
use axum::http::Method;
use axum::middleware::{from_fn_with_state, Next};
use axum::{response::Response, routing::post, Json};
use tokio::{fs::File, io::AsyncWriteExt, net::TcpListener, sync::Mutex};

/// Serve the node on the caller's runtime, using the existing `root/ws` repository.
pub(super) async fn serve(root: &Path) -> Node {
    let release = Arc::new(tokio::sync::Notify::new());
    let (state, store) = node_state(root, Arc::clone(&release)).await;
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind restart node");
    let addr = listener.local_addr().expect("restart node address");
    let log = File::options()
        .create(true)
        .append(true)
        .open(root.join("requests"))
        .await
        .expect("open request log");
    let router = create_router(state.clone())
        .layer(from_fn_with_state(Arc::new(Mutex::new(log)), log_request))
        .route(
            "/test-claim",
            post(move |Json(request): Json<NodeClaim>| async move {
                Json(claim(&state, request, addr.port()))
            }),
        );
    tokio::spawn(async move {
        let app = router.into_make_service_with_connect_info::<SocketAddr>();
        axum::serve(listener, app)
            .await
            .expect("serve restart node");
    });
    Node {
        base: format!("http://{addr}"),
        store,
        release,
    }
}

pub(super) struct Node {
    pub base: String,
    store: Arc<dyn Store>,
    pub release: Arc<tokio::sync::Notify>,
}

impl Node {
    /// Count accepted prompts too: starting one run does not by itself
    /// exclude sending a second prompt over its websocket.
    pub fn prompts(&self, root: &Path) -> Vec<String> {
        let Ok(agent) = AgentId::from_hex(&super::read(root, "agent")) else {
            return Vec::new();
        };
        self.store
            .scan_record(agent, 1, 100)
            .unwrap()
            .into_iter()
            .filter(|entry| entry.tx.tx_type == TransactionType::UserPrompt)
            .map(|entry| PromptPayload::from_bytes(&entry.tx.payload).unwrap().text)
            .collect()
    }
}

struct HeldReply(Arc<tokio::sync::Notify>);

#[async_trait::async_trait]
impl ModelProvider for HeldReply {
    async fn health_check(&self) -> bool {
        true
    }
    fn name(&self) -> &'static str {
        "mock"
    }

    async fn complete(&self, request: ModelRequest) -> Result<ModelResponse, ReasonerError> {
        self.0.notified().await;
        MockProvider::simple_response("restart-result")
            .complete(request)
            .await
    }
}

async fn node_state(
    root: &Path,
    release: Arc<tokio::sync::Notify>,
) -> (RouterState, Arc<dyn Store>) {
    let db = root.join("db");
    let store: Arc<dyn Store> = tokio::task::spawn_blocking(move || {
        Arc::new(RocksStore::open(db, false).expect("open restart node store"))
    })
    .await
    .expect("join store open");
    let provider: Arc<dyn ModelProvider + Send + Sync> = Arc::new(HeldReply(release));
    let workspace = root.join("ws");
    let scheduler = Arc::new(Scheduler::new(
        Arc::clone(&store),
        Arc::clone(&provider),
        Vec::new(),
        Vec::new(),
        workspace.clone(),
        None,
    ));
    let state = RouterState::new(RouterStateConfig {
        store: Arc::clone(&store),
        scheduler,
        provider,
        config: NodeConfig {
            cloud_node: true,
            data_dir: root.to_owned(),
            workspace: Some(workspace),
            ..NodeConfig::default()
        },
        tool_config: ToolConfig::default(),
        catalog: Arc::new(ToolCatalog::new()),
        domain_api: None,
        automaton_controller: None,
        automaton_bridge: None,
        memory_manager: None,
        skill_manager: None,
        secrets_vault: None,
        process_store: None,
        trigger_registrar: None,
        router_url: None,
    });
    (state, store)
}

async fn log_request(
    State(log): State<Arc<Mutex<File>>>,
    request: Request,
    next: Next,
) -> Response {
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map(MatchedPath::as_str);
    if matches!(
        (request.method(), route),
        (&Method::POST, Some("/tx" | "/v1/run"))
            | (
                &Method::GET,
                Some("/stream/{run_id}" | "/v1/run/{run_id}/status")
            )
    ) {
        let line = format!("{} {}\n", request.method(), request.uri());
        let mut log = log.lock().await;
        log.write_all(line.as_bytes())
            .await
            .expect("append request");
        log.flush().await.expect("flush request log");
    }
    next.run(request).await
}
