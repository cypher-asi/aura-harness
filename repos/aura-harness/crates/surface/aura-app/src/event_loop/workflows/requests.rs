//! Each `WorkflowRequest`, answered.

use super::summary::{detail, ignition, new_graph, problems, summary};
use super::{requested, Session};
use crate::event_loop::LoopState;
use aura_core_types::time::now_ms;
use aura_core_workflows::{Graph, RunId, Workflow, WorkflowId, WorkflowVersion};
use aura_store_db::workflows::SaveError;
use aura_ui::events::{SaveRejection, WorkflowRequest, WorkflowUpdate};

/// Most runs one `History` request returns.
const MAX_HISTORY: u16 = 200;

/// Answer `request`.
pub(in crate::event_loop) async fn handle(state: &mut LoopState<'_>, request: WorkflowRequest) {
    let Some(session) = Session::of(state) else {
        let id = requested(&request);
        let _ = state
            .commands
            .send(aura_ui::UiCommand::WorkflowUpdate(
                WorkflowUpdate::ActionFailed {
                    id,
                    message: "Workflows need the agent database, which this session has not".into(),
                },
            ))
            .await;
        return;
    };
    if session.hub.workflows.live.sweep_due() {
        super::runs::interrupt_left_over(&session).await;
    }
    let id = requested(&request);
    if let Err(error) = answer(&session, request).await {
        session.failed(id, format!("{error:#}")).await;
    }
}

async fn answer(session: &Session, request: WorkflowRequest) -> anyhow::Result<()> {
    use WorkflowRequest as R;
    match request {
        R::List => send_list(session).await?,
        R::Open(id) => open(session, id).await?,
        R::Create { name } => create(session, name, None).await?,
        R::Duplicate(id) => duplicate(session, id).await?,
        R::SaveGraph {
            id,
            base_version,
            graph,
        } => save(session, id, base_version, graph).await?,
        R::Rename {
            id,
            name,
            description,
        } => rename(session, id, name, description).await?,
        R::SetEnabled { id, enabled } => set_enabled(session, id, enabled).await?,
        R::Delete(id) => delete(session, id).await?,
        R::History { id, before, limit } => history(session, id, before, limit).await?,
        R::RunLog(run_id) => run_log(session, run_id).await?,
        R::RunNow { id, payload } => run_now(session, id, payload).await?,
        R::CancelRun(run_id) => {
            let cancelled = session.hub.workflows.live.cancel(&run_id);
            anyhow::ensure!(cancelled, "Run {run_id} isn't running");
        }
        R::RotateWebhookSecret { id } => rotate_secret(session, id).await?,
    }
    Ok(())
}

/// Send every workflow to the UI.
pub(super) async fn send_list(session: &Session) -> anyhow::Result<()> {
    let list = session
        .blocking(|store| {
            let mut list = Vec::new();
            for workflow in store.list()? {
                let last = store.runs(&workflow.id, None, 1)?.into_iter().next();
                let schedule = store.schedule(&workflow.id)?;
                list.push(summary(&workflow, last, schedule));
            }
            Ok(list)
        })
        .await?;
    session.send(WorkflowUpdate::SetList(list)).await;
    Ok(())
}

async fn get(session: &Session, id: &WorkflowId) -> anyhow::Result<Workflow> {
    let key = id.clone();
    session
        .blocking(move |store| Ok(store.get(&key)?))
        .await?
        .ok_or_else(|| anyhow::anyhow!("No workflow {id}"))
}

async fn send_detail(session: &Session, workflow: Workflow) {
    let view = detail(workflow, session.definitions.clone());
    session
        .send(WorkflowUpdate::SetWorkflow(Box::new(view)))
        .await;
}

async fn open(session: &Session, id: WorkflowId) -> anyhow::Result<()> {
    let workflow = get(session, &id).await?;
    send_detail(session, workflow).await;
    Ok(())
}

/// Store a new disabled workflow called `name`, with `graph` (a lone
/// manual ignition when `None`).
async fn create(session: &Session, name: String, graph: Option<Graph>) -> anyhow::Result<()> {
    let name = name.trim().to_string();
    anyhow::ensure!(!name.is_empty(), "A workflow needs a name");
    let now = now_ms();
    let id = WorkflowId::new(format!("wf-{}", uuid::Uuid::new_v4().simple()))?;
    let graph = match graph {
        Some(graph) => graph,
        None => new_graph()?,
    };
    let workflow = Workflow {
        id: id.clone(),
        name,
        description: String::new(),
        version: WorkflowVersion(1),
        enabled: false,
        graph,
        project_id: None,
        created_at_ms: now,
        updated_at_ms: now,
    };
    session
        .blocking(move |store| Ok(store.create(&workflow)?))
        .await?;
    session.send(WorkflowUpdate::Created { id }).await;
    send_list(session).await
}

async fn duplicate(session: &Session, id: WorkflowId) -> anyhow::Result<()> {
    let original = get(session, &id).await?;
    let name = format!("{} copy", original.name);
    create(session, name, Some(original.graph)).await
}

async fn save(
    session: &Session,
    id: WorkflowId,
    base: WorkflowVersion,
    graph: Graph,
) -> anyhow::Result<()> {
    if let Some(problem) = unsavable(&graph) {
        anyhow::bail!("Not saved: {problem}");
    }
    let key = id.clone();
    let saved = session
        .blocking(move |store| Ok(store.save_graph(&key, base, graph, now_ms())))
        .await?;
    match saved {
        Ok(workflow) => {
            let version = workflow.version;
            session.send(WorkflowUpdate::Saved { id, version }).await;
            send_detail(session, workflow).await;
            send_list(session).await
        }
        Err(SaveError::Stale { current }) => {
            let reason = SaveRejection::Stale;
            let rejected = WorkflowUpdate::SaveRejected {
                id: id.clone(),
                reason,
                current,
            };
            session.send(rejected).await;
            open(session, id).await
        }
        Err(SaveError::Missing) => {
            let reason = SaveRejection::Missing;
            let current = base;
            session
                .send(WorkflowUpdate::SaveRejected {
                    id,
                    reason,
                    current,
                })
                .await;
            Ok(())
        }
        Err(SaveError::Store(error)) => Err(error.into()),
    }
}

/// Apply `edit` to `id` as a new version, then send the list.
async fn edit(
    session: &Session,
    id: WorkflowId,
    edit: impl FnOnce(&mut Workflow) + Send + 'static,
) -> anyhow::Result<()> {
    session
        .blocking(move |store| Ok(store.edit(&id, now_ms(), edit)?))
        .await?;
    send_list(session).await
}

async fn rename(
    session: &Session,
    id: WorkflowId,
    name: String,
    description: Option<String>,
) -> anyhow::Result<()> {
    let name = name.trim().to_string();
    anyhow::ensure!(!name.is_empty(), "A workflow needs a name");
    edit(session, id, move |workflow| {
        workflow.name = name;
        if let Some(description) = description {
            workflow.description = description;
        }
    })
    .await
}

/// Turn `id`'s ignition on or off; on only when its graph can run.
async fn set_enabled(session: &Session, id: WorkflowId, enabled: bool) -> anyhow::Result<()> {
    if enabled {
        let workflow = get(session, &id).await?;
        if let Some(problem) = problems(&workflow.graph).into_iter().next() {
            anyhow::bail!("{} can't run yet: {}", workflow.name, problem.message);
        }
        anyhow::ensure!(
            ignition(&workflow).is_some(),
            "{} has no ignition",
            workflow.name
        );
    }
    edit(session, id, move |workflow| workflow.enabled = enabled).await
}

async fn delete(session: &Session, id: WorkflowId) -> anyhow::Result<()> {
    let key = id.clone();
    let deleted = session
        .blocking(move |store| Ok(store.delete(&key)?))
        .await?;
    anyhow::ensure!(deleted, "No workflow {id}");
    send_list(session).await
}

async fn history(
    session: &Session,
    id: WorkflowId,
    before: Option<u64>,
    limit: u16,
) -> anyhow::Result<()> {
    let key = id.clone();
    let limit = usize::from(limit.min(MAX_HISTORY));
    let runs = session
        .blocking(move |store| Ok(store.runs(&key, before, limit)?))
        .await?;
    session.send(WorkflowUpdate::SetHistory { id, runs }).await;
    Ok(())
}

async fn run_log(session: &Session, run_id: RunId) -> anyhow::Result<()> {
    let key = run_id.clone();
    let log = session
        .blocking(move |store| Ok(store.run_log(&key)?))
        .await?
        .ok_or_else(|| anyhow::anyhow!("No run {run_id}"))?;
    session.send(WorkflowUpdate::SetRunLog(log)).await;
    Ok(())
}

/// Start a run of `id` now, by hand, with `payload` as its ignition.
async fn run_now(
    session: &Session,
    id: WorkflowId,
    payload: Option<serde_json::Value>,
) -> anyhow::Result<()> {
    let workflow = get(session, &id).await?;
    if let Some(problem) = problems(&workflow.graph).into_iter().next() {
        anyhow::bail!("{} can't run yet: {}", workflow.name, problem.message);
    }
    let payload = payload.unwrap_or(serde_json::Value::Null);
    let fired_by = aura_core_workflows::IgnitionFireKind::Manual;
    super::runs::start(session, &session.hub, workflow, fired_by, payload)?;
    Ok(())
}

/// A new secret for the webhook ignition of `id`, shown once.
async fn rotate_secret(session: &Session, id: WorkflowId) -> anyhow::Result<()> {
    let workflow = get(session, &id).await?;
    let Some(aura_core_workflows::Ignition::Webhook { hook_id }) =
        super::summary::ignition(&workflow).cloned()
    else {
        anyhow::bail!("{} isn't started by a webhook", workflow.name);
    };
    let url = super::webhooks::url(session, &hook_id)
        .ok_or_else(|| anyhow::anyhow!("Webhooks aren't listening on this computer"))?;
    let secret = super::webhooks::new_secret();
    let (hook, hash, workflow_id) = (hook_id.clone(), super::webhooks::hash(&secret), id.clone());
    session
        .blocking(move |store| Ok(store.set_hook(&hook, &workflow_id, hash)?))
        .await?;
    session
        .send(WorkflowUpdate::WebhookSecret { id, url, secret })
        .await;
    Ok(())
}

/// Why `graph` can't be saved at all, if it can't: a schedule whose cron
/// or time zone the scheduler can't read would never fire, so it is
/// refused here, with the reason, rather than stored and skipped later.
/// Other problems (a draft missing its agent, say) are stored and shown.
fn unsavable(graph: &Graph) -> Option<aura_core_workflows::GraphError> {
    use aura_core_workflows::GraphError as E;
    graph
        .validate()
        .err()?
        .into_iter()
        .find(|problem| matches!(problem, E::BadTimezone { .. } | E::BadCron { .. }))
}
