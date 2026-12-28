//! Cloud startup runs outside the event loop. Until its machines are
//! accounted for, saved cloud work stays queued and local chats remain usable.

use super::*;
use crate::event_loop::restart_pace::Entry;

/// Own the unfinished connection so closing Aura stops it, too.
pub(super) struct Connection {
    hub: Arc<CloudHub>,
    task: tokio::task::JoinHandle<()>,
    installed: bool,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.task.abort();
        if !self.installed {
            self.hub.shutdown();
        }
    }
}

impl CloudState {
    pub(super) fn available_hub(&self) -> Option<Arc<CloudHub>> {
        self.hub()
            .or_else(|| self.connecting.as_ref().map(|c| Arc::clone(&c.hub)))
    }

    pub(super) fn finish_local_connection(&mut self) {
        if let Some(connection) = self.connecting.as_mut() {
            if connection.hub.placed().is_empty() {
                connection.task.abort();
                connection.task = tokio::spawn(async {});
            }
        }
    }

    pub(in crate::event_loop) fn connecting(&self) -> bool {
        self.connecting.is_some()
    }

    /// Cancellation safe: selecting another event leaves the join handle here.
    pub(in crate::event_loop) async fn connected(&mut self) -> Option<Arc<CloudHub>> {
        let Some(connection) = self.connecting.as_mut() else {
            return std::future::pending().await;
        };
        let result = (&mut connection.task).await;
        let mut connection = self.connecting.take()?;
        match result {
            Ok(()) => {
                connection.installed = true;
                Some(Arc::clone(&connection.hub))
            }
            Err(error) => {
                warn!(%error, "Cloud reconnection task failed");
                None
            }
        }
    }

    pub(super) fn awaiting_connection(&self, agent: AgentId) -> bool {
        self.connecting.as_ref().is_some_and(|connection| {
            self.shared.saved.lock().contains_key(&agent)
                || connection.hub.is_placed(agent)
                || connection.hub.machine_root(agent).is_some()
        })
    }
}

/// Start reconnecting without waiting on remote machines on the UI loop.
pub(super) async fn begin_connection(state: &mut LoopState<'_>) -> Result<(), String> {
    begin_reported(state, BootReporter::none()).await
}

pub(super) async fn begin_reported(
    state: &mut LoopState<'_>,
    boot: BootReporter,
) -> Result<(), String> {
    if state.cloud.hub().is_some() || state.cloud.connecting() {
        return Ok(());
    }
    let hub = prepare_hub(state, &boot).await?;
    let keep = kept_agents(state, &hub);
    let connecting = Arc::clone(&hub);
    let task = tokio::spawn(async move { connecting.start_reported(&keep, &boot).await });
    state.cloud.connecting = Some(Connection {
        hub,
        task,
        installed: false,
    });
    Ok(())
}

/// Publish the connected hub and follow old turns. Startup resumes queued
/// work after restoring the interrupted local turns, preserving their order.
pub(in crate::event_loop) async fn finish_connection(
    state: &mut LoopState<'_>,
    hub: Option<Arc<CloudHub>>,
    resume_pending: bool,
) {
    if let Some(hub) = &hub {
        install_hub(state, hub).await;
    }
    for pending in std::mem::take(&mut state.cloud.pending_moves) {
        pending.resume(state, hub.as_ref()).await;
    }
    if hub.is_none() {
        return;
    }
    if !resume_pending {
        // One agent at a time, as after a restart.
        let queued: HashSet<AgentId> = state
            .queued
            .items()
            .into_iter()
            .map(|(agent, _)| agent)
            .collect();
        for agent in queued {
            if !state.hub.is_running(agent) {
                state.hub.restart_pace.push(Entry::Queue(agent));
            }
        }
        crate::event_loop::restart_pace::start_next(state).await;
    }
}

/// Build the hub if a boxd key is set now, attach it to the agent host
/// and start the HOST publisher, showing on `boot` what it waits on.
pub(super) async fn ensure_hub(
    state: &mut LoopState<'_>,
    boot: &BootReporter,
) -> Result<Arc<CloudHub>, String> {
    if let Some(hub) = state.cloud.hub() {
        return Ok(hub);
    }
    if state.cloud.connecting.is_some() {
        return Err("Cloud reconnection is still in progress; try again shortly.".to_string());
    }
    let hub = prepare_hub(state, boot).await?;
    hub.start_reported(&kept_agents(state, &hub), boot).await;
    install_hub(state, &hub).await;
    Ok(hub)
}

/// Prepare locally; no machine lookup runs until the background task starts.
pub(super) async fn prepare_hub(
    state: &LoopState<'_>,
    _boot: &BootReporter,
) -> Result<Arc<CloudHub>, String> {
    let store = state
        .cloud
        .store
        .clone()
        .ok_or_else(|| "cloud agents need the main store".to_string())?;
    let hub = if let Some(provider) = crate::session::test_support::fleet() {
        CloudHub::new(
            aura_config::CloudConfig::defaults(),
            store,
            cloud_home(),
            provider,
            aura_engine_cloud::snapshots::AuraBinary::Installed,
        )
    } else if state.hub.is_cloud_hub() {
        let api = crate::hub_access::client().ok_or("Cloud hub needs an agent launch grant.")?;
        CloudHub::granted(
            Arc::clone(&state.auth),
            Arc::new(Grant(api)),
            store,
            cloud_home(),
        )
    } else {
        CloudHub::managed(Arc::clone(&state.auth), store, cloud_home())
    }
    .map_err(|err| err.to_string())?;
    attach_app(state, &hub);
    // Machines' commits credit the user, once their account is known.
    if let Some(integrations) = crate::integrations::get() {
        integrations.attach_cloud_hub(&hub);
    }
    follow::bring_back_archived(state, &hub).await;
    Ok(hub)
}

/// The agents whose machines `hub` takes back and never sweeps: every
/// live agent, including a coordinator with a stale archive flag. A
/// registry that doesn't list a placement must not cost it its machine.
pub(in crate::event_loop) fn kept_agents(state: &LoopState<'_>, hub: &CloudHub) -> HashSet<String> {
    // The managed fleet already retains skipped placements. For other
    // providers skipping a placement authorizes the orphan sweep to end
    // its machine, even when the registry is a stale recovery copy.
    let retain = !hub.managed_fleet() && archives::paused(&state.hub);
    let mut keep: HashSet<_> = hub.placed().into_iter().map(|(hex, _)| hex).collect();
    let mut archived = Vec::new();
    for agent in lock(&state.hub.registry).agents() {
        let hex = agent.agent_id().to_hex();
        if !agent.archived && !agent.removed {
            keep.insert(hex);
        } else if retain {
            continue;
        } else if agent.removed {
            keep.remove(&hex);
        } else if keep.remove(&hex) {
            archived.push(agent.agent_id());
        }
    }
    for id in archived {
        if placement::live_channel(&state.hub, id) {
            keep.insert(id.to_hex());
        }
    }
    keep
}

async fn install_hub(state: &mut LoopState<'_>, hub: &Arc<CloudHub>) {
    // Reaches live on the hub only: what members mail goes through the
    // inbox from the start.
    crate::event_loop::inbox::refresh_reach(&state.hub, hub).await;
    *state.cloud.shared.hub.lock() = Some(Arc::clone(hub));
    state
        .processes
        .set_remote(Arc::new(MachineRows(Arc::downgrade(hub))));
    follow::follow_unfinished(state, hub).await;
    super::resume_archives(state, aura_core_types::time::now_ms(), false);
    start_publisher(state);
    // Boxed: making an agent local can deliver work, which can connect.
    Box::pin(super::local_fallback::brought_home(state, hub)).await;
}

/// Give a new `hub` what it shares with the app: the agent host, the
/// inbox members' requests from their machines are filed in, the session
/// checkpoints, the record observer, the trace store and the current owner.
fn attach_app(state: &LoopState<'_>, hub: &Arc<CloudHub>) {
    if state.hub.is_cloud_hub() {
        hub.set_current_owner(owners::current(state));
    } else {
        plan_push::install_owner(&state.auth, hub);
    }
    // Attaching the runner wakes pending lease reads immediately.
    crate::github_broker::install(hub, state.hub.is_cloud_hub(), &state.auth);
    crate::event_loop::factory::runner::attach_cloud(hub);
    crate::event_loop::checkpoints::attach_cloud(&state.hub, hub);
    if let Some(agents) = &state.hub.agents {
        hub.attach_host(agents.host());
    }
    hub.attach_desk(Arc::new(crate::event_loop::inbox::MachineMail(
        Arc::downgrade(&state.hub),
    )));
    if let Some(checkpoints) = &state.hub.factory.checkpoints {
        hub.attach_sessions(checkpoints.clone());
    }
    if let Some(observer) = &state.hub.factory.record_observer {
        hub.attach_observer(Arc::clone(observer));
    }
    if let Some(traces) = state.hub.traces.store() {
        hub.attach_traces(traces);
    }
    hub.set_app_tools(Arc::new(
        crate::event_loop::channels::surface::ChannelHubTools::new(&state.hub, Arc::downgrade(hub)),
    ));
    // Managed VMs renew just the selected plan via Aura API on each turn,
    // from the account this app's own calls would take.
    // Only legacy fleets push credentials directly to boxd.
    hub.set_plan_choice(Arc::new(plan_choice::BookChoice::new(
        crate::harness::plan_book(),
    )));
    if !hub.managed_fleet() {
        plan_push::attach(&state.auth, hub);
    }
}

/// The hub, started if need be. With a `console`, it shows at once, the
/// start as its first stage with each machine taken back.
pub(super) async fn connect(
    state: &mut LoopState<'_>,
    _agent: AgentId,
    console: Option<&BootConsoleUi>,
) -> Result<Arc<CloudHub>, String> {
    if let Some(why) = zid_refusal(state) {
        return Err(why.to_string());
    }
    let Some(console) = console else {
        return ensure_hub(state, &BootReporter::none()).await;
    };
    console.begin().await;
    if let Some(hub) = state.cloud.hub() {
        return Ok(hub);
    }
    console
        .report(async |boot| boot.run(BootStage::Connect, ensure_hub(state, &boot)).await)
        .await
}

/// Use the same signed client as heartbeats, GitHub and gateway tokens. No
/// desktop bearer or private reservation receipt can bootstrap a node.
struct Grant(Arc<aura_hub_client::HubApi>);

#[async_trait::async_trait]
impl aura_engine_cloud::AgentGrant for Grant {
    fn owner(&self) -> aura_core_auth::Owner {
        aura_core_auth::Owner::from_subject(&self.0.identity().user)
            .unwrap_or(aura_core_auth::Owner::Local)
    }
    fn origin(&self) -> &str {
        &self.0.identity().origin
    }
    async fn request(
        &self,
        method: reqwest::Method,
        path: &str,
    ) -> aura_engine_cloud::CloudResult<reqwest::RequestBuilder> {
        self.0
            .agent_request(method, path)
            .await
            .map_err(|e| aura_engine_cloud::CloudError::Auth(e.to_string()))
    }
}

/// Why new cloud work can't start: no ZID sign-in while the rule is on
/// (`aura_engine_cloud::zid_gate`, where it is tested). Taking machines
/// back and bringing agents home don't come here. Unit tests run signed
/// out with fake hubs, so the rule is off in them.
pub(super) fn zid_refusal(state: &LoopState<'_>) -> Option<&'static str> {
    if state.hub.is_cloud_hub() {
        return (!matches!(owners::current(state), aura_core_auth::Owner::Zid { .. }))
            .then_some("Cloud hub needs an agent launch grant.");
    }
    let mut config = state
        .cloud
        .hub()
        .map_or_else(aura_config::CloudConfig::from_env_or_defaults, |hub| {
            hub.config().clone()
        });
    if cfg!(test) {
        config.require_zid = false;
    }
    aura_engine_cloud::zid_gate::zid_refusal(&config, &state.auth.owner())
}

#[cfg(test)]
impl CloudState {
    pub(in crate::event_loop) fn connect_for_test(
        &mut self,
        hub: Arc<CloudHub>,
        task: tokio::task::JoinHandle<()>,
    ) {
        self.connecting = Some(Connection {
            hub,
            task,
            installed: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_hub_client::{HubApi, HubIdentity, HubKey};
    use axum::{routing::post, Json, Router};
    use serde_json::{json, Value};

    fn signed_claims() -> Router {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let issued = Arc::new(AtomicUsize::new(0));
        Router::new()
            .route(
                "/v1/hub/token",
                post(move || {
                    let n = issued.fetch_add(1, Ordering::SeqCst);
                    async move { Json(json!({"access_token":format!("test{n}"), "expires_in":30})) }
                }),
            )
            .route(
                "/v1/cloud/launches/claim",
                post(|headers: axum::http::HeaderMap| async move {
                    assert!(headers.contains_key("dpop"));
                    assert_eq!(headers["x-aura-cloud-hub"], "1");
                    Json(json!(headers["authorization"].to_str().unwrap()))
                }),
            )
    }

    #[tokio::test]
    async fn keyless_coordinator_reexchanges_short_tokens_on_recovery() {
        use aura_engine_cloud::AgentGrant;
        let app = signed_claims();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let identity = HubIdentity {
            origin: format!("http://{}", listener.local_addr().unwrap()),
            hub_id: "hub".into(),
            user: "user".into(),
        };
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let api = HubApi::new(
            identity,
            HubKey::from_seed(&[1; 32]),
            Duration::from_secs(5),
        )
        .unwrap();
        let grant = Grant(Arc::new(api));
        for n in 0..2 {
            let response = grant
                .request(reqwest::Method::POST, "/v1/cloud/launches/claim")
                .await
                .unwrap()
                .send()
                .await
                .unwrap();
            assert_eq!(
                response.json::<Value>().await.unwrap(),
                format!("DPoP test{n}")
            );
        }
        assert!(grant
            .request(reqwest::Method::POST, "/v1/cloud/fleet/runner/managed")
            .await
            .is_err());
        server.abort();
    }
}
