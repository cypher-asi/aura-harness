//! The terminal UI's workflow canvas against the real workflow session:
//! what the canvas sends is answered by the store and the engine, and what
//! they answer is what the canvas shows.

use super::*;
use aura_ui_terminal::canvas::Edit;
use aura_ui_terminal::App;

/// A terminal UI sending its events to `tx`.
pub(super) fn ui(tx: mpsc::Sender<UiEvent>) -> App {
    App::new().with_event_sender(tx)
}

/// Hand every event `ui` sent to the loop, and every workflow update the
/// loop sent back to `ui`, until neither has more.
pub(super) async fn exchange(
    state: &mut LoopState<'_>,
    links: &mpsc::Sender<auth::LinkOutcome>,
    (ui, events): (&mut App, &mut mpsc::Receiver<UiEvent>),
    commands: &mut mpsc::Receiver<UiCommand>,
) {
    loop {
        let mut moved = false;
        while let Ok(event) = events.try_recv() {
            moved = true;
            handle_ui_event(state, event, links).await;
        }
        for update in updates(commands) {
            moved = true;
            ui.process_command(UiCommand::WorkflowUpdate(update));
        }
        if !moved {
            return;
        }
    }
}

/// The canvas's node `id`'s place on the canvas.
fn node_at(ui: &App, id: &str) -> Option<(u16, u16)> {
    let workflow = ui.open_workflow_state()?;
    workflow.editor.graph().node(id).map(|node| node.at)
}

/// The canvas and the session it talks to.
pub(super) struct Talk<'s, 'a> {
    pub(super) state: &'s mut LoopState<'a>,
    pub(super) links: mpsc::Sender<auth::LinkOutcome>,
    pub(super) commands: &'s mut mpsc::Receiver<UiCommand>,
    pub(super) canvas: App,
    pub(super) events: mpsc::Receiver<UiEvent>,
}

impl Talk<'_, '_> {
    pub(super) async fn settle(&mut self) {
        let pair = (&mut self.canvas, &mut self.events);
        exchange(self.state, &self.links, pair, self.commands).await;
    }

    fn stored(&self, id: &WorkflowId) -> aura_core_workflows::Workflow {
        let store = self.state.hub.workflows.store.clone().unwrap();
        store.get(id).unwrap().unwrap()
    }

    fn version(&self) -> WorkflowVersion {
        self.canvas
            .open_workflow_base()
            .expect("the stored workflow")
            .version
    }
}

/// Node `node` of `workflow`: its label and where it is.
fn placed(workflow: &aura_core_workflows::Workflow, node: &str) -> (String, (f32, f32)) {
    let found = workflow.graph.nodes.iter().find(|n| n.id.as_str() == node);
    let found = found.expect("the node");
    (found.label.clone(), (found.position.x, found.position.y))
}

/// Opened, the canvas shows the stored graph at its version.
async fn opens(talk: &mut Talk<'_, '_>, id: &WorkflowId) {
    talk.canvas.open_workflow_canvas(id.as_str());
    talk.settle().await;
    assert_eq!(talk.version(), WorkflowVersion(2));
    assert_eq!(
        node_at(&talk.canvas, "review"),
        Some((0, 0)),
        "where the core put it"
    );
}

/// A node moved on the canvas is stored where it was dropped.
async fn saves_a_move(talk: &mut Talk<'_, '_>, id: &WorkflowId) {
    let moved = Edit::MoveNode {
        id: "review".to_string(),
        at: (60, 10),
    };
    assert!(talk.canvas.edit_workflow(moved));
    talk.settle().await;
    assert_eq!(talk.version(), WorkflowVersion(3));
    assert_eq!(placed(&talk.stored(id), "review").1, (60.0, 10.0));
}

/// A move made on a version someone else saved over is refused, the
/// stored graph reloaded, the move replayed onto it and saved: both kept.
async fn replays_onto_a_newer_save(talk: &mut Talk<'_, '_>, id: &WorkflowId) {
    let mut elsewhere = talk.stored(id).graph;
    let write = elsewhere
        .nodes
        .iter_mut()
        .find(|n| n.id.as_str() == "write");
    write.unwrap().label = "Draft".to_string();
    let save = R::SaveGraph {
        id: id.clone(),
        base_version: WorkflowVersion(3),
        graph: elsewhere,
    };
    ask(talk.state, &talk.links, save).await;
    updates(talk.commands);
    let again = Edit::MoveNode {
        id: "write".to_string(),
        at: (30, 10),
    };
    assert!(talk.canvas.edit_workflow(again));
    talk.settle().await;
    let now = talk.stored(id);
    assert_eq!(now.version, WorkflowVersion(5));
    let (label, at) = placed(&now, "write");
    assert_eq!(label, "Draft", "the other save is kept");
    assert_eq!(at, (30.0, 10.0), "and the move");
    assert_eq!(talk.version(), WorkflowVersion(5));
}

#[tokio::test]
async fn the_canvas_opens_saves_reloads_when_stale_and_shows_a_run() {
    use aura_ui_terminal::canvas::RunStatus;
    let (fixture, mut commands) = fixture();
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let id = saved_two_steps(&mut state, &links, &mut commands, "Notes").await;
    updates(&mut commands);
    let (tx, events) = mpsc::channel(64);
    let mut talk = Talk {
        state: &mut state,
        links,
        commands: &mut commands,
        canvas: ui(tx),
        events,
    };
    opens(&mut talk, &id).await;
    saves_a_move(&mut talk, &id).await;
    replays_onto_a_newer_save(&mut talk, &id).await;

    // Run it: the history and each node follow the engine to the end.
    talk.canvas.run_open_workflow();
    talk.settle().await;
    for _ in 0..2 {
        run_next_node(&fixture, talk.state, &mut notices, &mut done).await;
        talk.settle().await;
    }
    // The engine ends the run on its own task; its last word follows.
    run_end(talk.state, &id).await;
    let ended = |talk: &Talk<'_, '_>| {
        let open = talk.canvas.open_workflow_state();
        let run = open.and_then(|open| open.runs.first());
        run.is_some_and(|run| run.status != RunStatus::Running)
    };
    let waited = tokio::time::timeout(Duration::from_secs(10), async {
        while !ended(&talk) {
            talk.settle().await;
            tokio::task::yield_now().await;
        }
    })
    .await;
    assert!(waited.is_ok(), "the run's end reaches the canvas");
    let open = talk.canvas.open_workflow_state().unwrap();
    let run = open.runs.first().expect("the run is listed");
    assert_eq!(run.status, RunStatus::Ok, "{run:?}");
    assert_eq!(
        run.status_of("review"),
        Some(RunStatus::Ok),
        "each node's dot"
    );
}

#[tokio::test]
async fn the_canvas_shows_a_webhook_secret_and_regenerating_replaces_it() {
    use super::hooks::{hooked, post_hook};
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let (id, _, first) = hooked(&mut state, &links, &mut commands).await;
    updates(&mut commands);
    let (tx, events) = mpsc::channel(64);
    let mut talk = Talk {
        state: &mut state,
        links,
        commands: &mut commands,
        canvas: ui(tx),
        events,
    };
    talk.canvas.open_workflow_canvas(id.as_str());
    talk.settle().await;
    assert!(
        talk.canvas.open_workflow_state().unwrap().secret.is_none(),
        "not shown again"
    );

    // Regenerate, as the ignition's button does: a new secret, shown once.
    talk.canvas.regenerate_webhook_secret();
    talk.settle().await;
    let shown = talk.canvas.open_workflow_state().unwrap().secret.clone();
    let second = shown.expect("the new secret is shown").secret;
    assert_ne!(second, first);

    // The old one no longer opens the hook; the new one does.
    let router = crate::event_loop::workflows::test_hooks(
        crate::event_loop::workflows::test_session(talk.state),
    );
    assert_eq!(
        post_hook(&router, "h1", Some(&first), Vec::new()).await,
        401
    );
    assert_ne!(
        post_hook(&router, "h1", Some(&second), Vec::new()).await,
        401
    );
}
