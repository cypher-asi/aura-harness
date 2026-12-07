//! An account's always-on harness. Deploy one isolated process and volume per
//!
//! Layer: surface
//! owner, behind HTTPS. All devices attach to the same running session.
use anyhow::{ensure, Context};
use aura_app::session::{self, SessionOptions};
use aura_auth_zos::ZosClient;
use aura_client::{Account, Snapshot};
use aura_ui::{ApprovalLevel, UiEvent};
use axum::{
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::Response,
    routing::{get, post},
    Router,
};
use std::{path::PathBuf, sync::Arc};
use tokio::sync::{mpsc, watch, Mutex};
use uuid::Uuid;

mod auth;
mod commands;
mod directory;
mod placement;
mod projection;
#[cfg(test)]
mod tests;

struct Service {
    epoch: Uuid,
    host: placement::Host,
    owner: auth::Owner,
    events: mpsc::Sender<UiEvent>,
    state: watch::Sender<Snapshot>,
    journal: Mutex<commands::Journal>,
    file: PathBuf,
}

type Shared = Arc<Service>;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init()
        .ok();
    if let Some(file) = std::env::var_os("AURA_ACCOUNT_DIRECTORY") {
        return directory::serve(&PathBuf::from(file)).await;
    }
    serve_account().await
}

async fn serve_account() -> anyhow::Result<()> {
    let (owner, dir) = account_paths()?;
    tokio::fs::create_dir_all(&dir).await?;
    let _volume_lock =
        aura_exec_merge_queue::FileLock::try_exclusive(&dir.join("native-account.lock"))?
            .context("Another account service is using this volume")?;
    let listener = tokio::net::TcpListener::bind(
        std::env::var("AURA_ACCOUNT_LISTEN").unwrap_or_else(|_| "127.0.0.1:8787".into()),
    )
    .await?;
    let file = dir.join("native-account.json");
    let journal = commands::Journal::load(&file)?;
    ensure!(
        journal.owner.as_deref().is_none_or(|id| id == owner),
        "Volume belongs to another account"
    );
    let mut journal = journal;
    journal.owner = Some(owner.clone());
    journal.save(&file)?;
    let host = placement::configured(&dir)?;
    let options = SessionOptions {
        dir: Some(dir.clone()),
        approval: Some(ApprovalLevel::Ask),
        open_on: journal.coordinator.clone().map(session::OpenOn::Agent),
        ..Default::default()
    };
    let session = session::start_account(&options, &owner).await?;
    let state = initial_state(&host, journal.desired);
    let svc = Arc::new(Service {
        epoch: Uuid::new_v4(),
        host,
        owner: auth::Owner::new(owner, Box::new(ZosClient::new()?)),
        file,
        state,
        events: session.events,
        journal: Mutex::new(journal),
    });
    let projector = tokio::spawn(project(svc.clone(), session.commands));
    let api = router(svc);
    let serving = axum::serve(listener, api)
        .with_graceful_shutdown(shutdown())
        .await;
    let result = session.task.finish().await;
    projector.abort();
    serving?;
    result
}

fn initial_state(
    host: &placement::Host,
    desired: aura_client::Location,
) -> watch::Sender<Snapshot> {
    let (state, _) = watch::channel(Snapshot {
        revision: Uuid::new_v4(),
        account: Account {
            requested_location: desired,
            location: (!host.is_workstation()).then_some(aura_client::Location::Cloud),
            ..Default::default()
        },
    });
    state
}

fn account_paths() -> anyhow::Result<(String, PathBuf)> {
    let owner = std::env::var("AURA_ACCOUNT_OWNER")
        .context("Set AURA_ACCOUNT_OWNER to the immutable ZOS account ID")?;
    ensure!(!owner.trim().is_empty(), "Empty account owner");
    let home = std::env::var_os("AURA_HOME")
        .map(PathBuf::from)
        .context("Set a dedicated absolute AURA_HOME for this account")?;
    ensure!(home.is_absolute(), "AURA_HOME must be absolute");
    let dir = PathBuf::from(
        std::env::var_os("AURA_DATA_DIR").context("Set a dedicated persistent AURA_DATA_DIR")?,
    );
    Ok((owner, dir))
}
fn router(svc: Shared) -> Router {
    Router::new()
        .route("/v1/account/state", get(commands::snapshot))
        .route("/v1/account/commands", post(commands::command))
        .layer(DefaultBodyLimit::max(15 * 1024 * 1024))
        .route_layer(middleware::from_fn_with_state(svc.clone(), authorize))
        .route("/health", get(health))
        .with_state(svc)
}

async fn health(State(svc): State<Shared>) -> StatusCode {
    if svc.state.borrow().account.coordinator.is_empty() || svc.events.is_closed() {
        StatusCode::SERVICE_UNAVAILABLE
    } else {
        StatusCode::NO_CONTENT
    }
}

async fn authorize(
    State(svc): State<Shared>,
    headers: HeaderMap,
    request: axum::extract::Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let token = headers
        .get("authorization")
        .and_then(|h| h.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| !v.is_empty())
        .ok_or(StatusCode::UNAUTHORIZED)?;
    svc.owner.check(token).await?;
    Ok(next.run(request).await)
}

async fn project(svc: Shared, mut updates: mpsc::Receiver<aura_ui::UiCommand>) {
    let mut focus = String::new();
    let mut placed = false;
    while let Some(cmd) = updates.recv().await {
        let opening_agent = matches!(cmd, aura_ui::UiCommand::SetActiveAgent(_));
        let mut journal = svc.journal.lock().await;
        svc.state.send_if_modified(|state| {
            if let aura_ui::UiCommand::SetPlacement {
                agent_id,
                state: place,
            } = &cmd
            {
                if svc.host.is_workstation() && agent_id == &state.account.coordinator {
                    state.account.location = if place.moving.is_some() {
                        None
                    } else {
                        Some(match place.placement {
                            aura_ui::host::PlacementView::Cloud => aura_client::Location::Cloud,
                            aura_ui::host::PlacementView::Local => aura_client::Location::Local,
                        })
                    };
                    state.revision = Uuid::new_v4();
                    return true;
                }
            }
            if !projection::apply(&mut state.account, &mut focus, cmd) {
                return false;
            }
            for (id, draft) in &journal.drafts {
                if let Some(chat) = state.account.agents.get_mut(id) {
                    chat.draft.clone_from(draft);
                }
            }
            if let Some(id) = &journal.coordinator {
                state.account.coordinator.clone_from(id);
            }
            state.revision = Uuid::new_v4();
            true
        });

        anchor(&svc, &mut journal);
        drop(journal);
        if opening_agent && !placed {
            placed = true;
            let id = svc.state.borrow().account.coordinator.clone();
            placement::start(&svc, id).await;
        }
    }
}

fn anchor(svc: &Shared, journal: &mut commands::Journal) {
    if journal.coordinator.is_none() {
        let id = svc.state.borrow().account.coordinator.clone();
        if !id.is_empty() {
            journal.coordinator = Some(id);
            if let Err(error) = journal.save(&svc.file) {
                eprintln!("Saving coordinator identity: {error}");
            }
        }
    }
}

async fn shutdown() {
    #[cfg(unix)]
    if let Ok(mut stop) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = stop.recv() => {} }
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
}
