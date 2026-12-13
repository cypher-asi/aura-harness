//! Cloud startup runs outside the event loop. Until its machines are
//! accounted for, saved cloud work stays queued and local chats remain usable.

use super::*;
use crate::event_loop::cloud_mode::boxd_key;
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
    if state.cloud.hub().is_some() || state.cloud.connecting() {
        return Ok(());
    }
    let hub = prepare_hub(state, &BootReporter::none()).await?;
    let keep = kept_agents(state);
    let connecting = Arc::clone(&hub);
    let task = tokio::spawn(async move { connecting.start(&keep).await });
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
    let Some(hub) = hub else { return };
    install_hub(state, &hub).await;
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
    hub.start_reported(&kept_agents(state), boot).await;
    install_hub(state, &hub).await;
    Ok(hub)
}

/// Prepare locally; no machine lookup runs until the background task starts.
pub(super) async fn prepare_hub(
    state: &LoopState<'_>,
    boot: &BootReporter,
) -> Result<Arc<CloudHub>, String> {
    let mut config = boot
        .wait(
            BootStage::Connect,
            "reading the cloud settings",
            None,
            // The panel's stored key over the environment's (blocking IO).
            tokio::task::spawn_blocking(|| {
                aura_config::CloudConfig::reload().map(crate::integrations::cloud::cloud_config)
            }),
        )
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| err.to_string())?;
    if state.hub.is_cloud_hub() {
        let key_file = std::path::Path::new(boxd_key::HUB_BOXD_KEY_FILE);
        config = boxd_key::with_hub_key(config, key_file).await?;
    }
    if !config.is_configured() {
        return Err(aura_config::MISSING_CREDENTIAL_NOTICE.to_string());
    }
    // A cloud hub's own boxd key reaches only the org's shared machines.
    config.shared_machines = state.hub.is_cloud_hub();
    let store = state
        .cloud
        .store
        .clone()
        .ok_or_else(|| "cloud agents need the main store".to_string())?;
    let hub = CloudHub::from_config(config, store, cloud_home()).map_err(|err| err.to_string())?;
    attach_app(state, &hub);
    // Machines' commits credit the user, once their account is known.
    if let Some(integrations) = crate::integrations::get() {
        integrations.attach_cloud_hub(&hub);
    }
    follow::bring_back_archived(state, &hub).await;
    Ok(hub)
}

fn kept_agents(state: &LoopState<'_>) -> HashSet<String> {
    lock(&state.hub.registry)
        .agents()
        .iter()
        .filter(|agent| !agent.archived && !agent.removed)
        .map(|agent| agent.agent_id().to_hex())
        .collect()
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
    start_publisher(state);
}

/// Give a new `hub` what it shares with the app: the agent host, the
/// inbox members' requests from their machines are filed in, the session
/// checkpoints, the record observer, the trace store, the current owner
/// and the users' plan credentials.
fn attach_app(state: &LoopState<'_>, hub: &Arc<CloudHub>) {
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
    hub.set_current_owner(state.auth.owner());
    hub.set_app_tools(Arc::new(
        crate::event_loop::channels::surface::ChannelHubTools::new(&state.hub, Arc::downgrade(hub)),
    ));
    plan_push::attach(&state.auth, hub);
    // Aura's GitHub App's tokens, from aura-api unless the hub holds a key.
    crate::github_broker::install(hub, state.hub.is_cloud_hub(), &state.auth);
}

/// The hub, started if need be. With a `console`, it shows at once, the
/// start as its first stage with each machine taken back.
pub(super) async fn connect(
    state: &mut LoopState<'_>,
    agent: AgentId,
    console: Option<&BootConsoleUi>,
) -> Result<Arc<CloudHub>, String> {
    // A keyless cloud hub authenticates coordinator starts with its grant,
    // not a desktop sign-in. Only a new placement has a boot console.
    if let Some(console) = console {
        if state.hub.is_cloud_hub()
            && crate::event_loop::channels::is_coordinator_agent(&state.hub, agent)
            && boxd_key::read_hub_key(std::path::Path::new(boxd_key::HUB_BOXD_KEY_FILE))
                .await?
                .is_none()
        {
            console.begin().await;
            return console
                .within(keyless_coordinator(crate::hub_access::client(), agent))
                .await;
        }
    }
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
    let (boot, events) = BootReporter::channel();
    let shown = console.pump(events);
    let hub = console
        .within(boot.run(BootStage::Connect, ensure_hub(state, &boot)))
        .await;
    drop(boot);
    let _ = shown.await;
    hub
}

/// A reservation alone cannot serve work. Keep both moves and first starts
/// on their failure paths until the reserved machine can be bootstrapped.
async fn keyless_coordinator(
    api: Option<Arc<aura_hub_client::HubApi>>,
    agent: AgentId,
) -> Result<Arc<CloudHub>, String> {
    let api = api.ok_or_else(|| {
        "This cloud hub needs a grant to reserve a coordinator machine.".to_string()
    })?;
    // Reservation requires Active; the first periodic heartbeat may still be pending.
    api.heartbeat(aura_ui_wire::WIRE_VERSION, true)
        .await
        .map_err(|err| err.to_string())?;
    let machine = api
        .reserve_coordinator(&agent.to_hex())
        .await
        .map_err(|err| err.to_string())?;
    Err(format!(
        "Coordinator machine {machine} was reserved but not bootstrapped; the coordinator has not started."
    ))
}

/// Why new cloud work can't start: no zID sign-in while the rule is on
/// (`aura_engine_cloud::zid_gate`, where it is tested). Taking machines
/// back and bringing agents home don't come here. Unit tests run signed
/// out with fake hubs, so the rule is off in them.
pub(super) fn zid_refusal(state: &LoopState<'_>) -> Option<&'static str> {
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

    #[tokio::test]
    async fn a_keyless_coordinator_needs_a_grant_and_a_reservation_is_not_a_placement() {
        let agent = AgentId::new([0xab; 32]);
        let missing = keyless_coordinator(None, agent).await.err().unwrap();
        assert!(missing.contains("grant"));

        use std::sync::atomic::{AtomicBool, Ordering};
        let active = Arc::new(AtomicBool::new(false));
        let heartbeat = Arc::clone(&active);
        let app = Router::new()
            .route(
                "/v1/hub/heartbeat",
                post(move |Json(body): Json<Value>| async move {
                    assert_eq!(body["state"], "active");
                    heartbeat.store(true, Ordering::SeqCst);
                    Json(json!({}))
                }),
            )
            .route(
                "/v1/hub/token",
                post(|| async { Json(json!({"access_token": "test", "expires_in": 900})) }),
            )
            .route(
                "/v1/hub/cloud/coordinator",
                post(move |headers: axum::http::HeaderMap, Json(body): Json<Value>| async move {
                    assert!(active.load(Ordering::SeqCst));
                    assert_eq!(headers["authorization"], "DPoP test");
                    assert!(headers.contains_key("dpop"));
                    assert_eq!(body, json!({"agent_id": "ab".repeat(32)}));
                    Json(json!({"machine": "reserved-1"}))
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let identity = HubIdentity {
            origin: format!("http://{}", listener.local_addr().unwrap()),
            hub_id: "hub".into(),
            user: "user".into(),
        };
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let api = HubApi::new(identity, HubKey::from_seed(&[1; 32]), Duration::from_secs(5)).unwrap();
        let why = keyless_coordinator(Some(Arc::new(api)), agent).await.err().unwrap();
        server.abort();
        assert!(why.contains("reserved-1") && why.contains("not bootstrapped"), "{why}");
    }
}
