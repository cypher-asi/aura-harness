//! The workflow API, runs, schedules and webhooks, through the event loop.

pub(super) use super::*;
pub(super) use aura_core_workflows::{WorkflowId, WorkflowVersion};
pub(super) use aura_ui::events::{WorkflowRequest as R, WorkflowUpdate as U};

pub(super) fn updates(commands: &mut mpsc::Receiver<UiCommand>) -> Vec<U> {
    drain(commands)
        .into_iter()
        .filter_map(|(_, command)| match command {
            UiCommand::WorkflowUpdate(update) => Some(update),
            _ => None,
        })
        .collect()
}

pub(super) async fn ask(
    state: &mut LoopState<'_>,
    links: &mpsc::Sender<auth::LinkOutcome>,
    request: R,
) {
    handle_ui_event(state, UiEvent::WorkflowRequest(request), links).await;
}

/// The id `Created` named among `sent`.
pub(super) fn created(sent: &[U]) -> WorkflowId {
    sent.iter()
        .find_map(|update| match update {
            U::Created { id } => Some(id.clone()),
            _ => None,
        })
        .expect("a Created")
}

pub(super) fn listed(sent: &[U]) -> Vec<(String, bool)> {
    sent.iter()
        .rev()
        .find_map(|update| match update {
            U::SetList(list) => Some(list.iter().map(|w| (w.name.clone(), w.enabled)).collect()),
            _ => None,
        })
        .expect("a SetList")
}

/// ignition -> write -> review, both run here by the first permanent agent.
pub(super) fn two_steps(definition: &str) -> aura_core_workflows::Graph {
    use aura_core_workflows::{
        AgentNode, Edge, EdgeId, Graph, Ignition, Node, NodeId, NodeKind, Placement, Position,
        Retry, Template,
    };
    let node = |id: &str, kind| Node {
        id: NodeId::new(id).unwrap(),
        label: id.to_string(),
        position: Position::default(),
        kind,
    };
    let agent = |prompt: &str| {
        NodeKind::Agent(AgentNode {
            definition: definition.to_string(),
            instructions: Template(prompt.to_string()),
            placement: Placement::Local,
            model: None,
            timeout_ms: 60_000,
            retry: Retry::default(),
        })
    };
    let edge = |id: &str, from: &str, to: &str| Edge {
        id: EdgeId::new(id).unwrap(),
        from: NodeId::new(from).unwrap(),
        to: NodeId::new(to).unwrap(),
    };
    Graph {
        nodes: vec![
            node("go", NodeKind::Ignition(Ignition::Manual)),
            node("write", agent("Write the {{ignition.topic}} notes")),
            node("review", agent("Review this: {{previous.output}}")),
        ],
        edges: vec![edge("e1", "go", "write"), edge("e2", "write", "review")],
    }
}

/// The log of `id`'s newest run, once it has ended.
pub(super) async fn run_end(state: &LoopState<'_>, id: &WorkflowId) -> aura_core_workflows::RunLog {
    let store = state.hub.workflows.store.clone().unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(run) = store.runs(id, None, 1).unwrap().into_iter().next() {
                if run.status.is_over() {
                    break store.run_log(&run.run_id).unwrap().unwrap();
                }
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the run ends")
}

/// Hand the next node's turn to its agent and run it out; returns the
/// prompt it was given.
pub(super) async fn run_next_node(
    fixture: &Fixture,
    state: &mut LoopState<'_>,
    notices: &mut tokio::sync::mpsc::UnboundedReceiver<notices::Notice>,
    done: &mut mpsc::Receiver<WorkDone>,
) -> String {
    let notice = tokio::time::timeout(Duration::from_secs(10), notices.recv())
        .await
        .expect("a node's turn")
        .expect("notices open");
    let prompt = notice.prompt.clone();
    let agent = notice.to;
    notices::handle_notice(state, notice).await;
    fixture.gate.add_permits(1);
    while state.hub.is_running(agent) {
        let finished = next_done(done).await;
        handle_work_done(state, finished).await;
    }
    prompt
}

/// A workflow called `name` stored with [`two_steps`]; its id.
pub(super) async fn saved_two_steps(
    state: &mut LoopState<'_>,
    links: &mpsc::Sender<auth::LinkOutcome>,
    commands: &mut mpsc::Receiver<UiCommand>,
    name: &str,
) -> WorkflowId {
    let definition = subagents::lock(&state.hub.definitions).all()[0]
        .name
        .clone();
    ask(state, links, R::Create { name: name.into() }).await;
    let id = created(&updates(commands));
    let save = R::SaveGraph {
        id: id.clone(),
        base_version: WorkflowVersion(1),
        graph: two_steps(&definition),
    };
    ask(state, links, save).await;
    id
}

mod api;
mod canvas;
mod hooks;
mod list;
mod runs;
mod schedules;
