//! The WORKFLOWS tab against the real workflows store: each key's request
//! is answered by the store, and the list the store sends back is what the
//! tab shows, including when a run ends.

use super::canvas::{ui, Talk};
use super::*;
use aura_ui_terminal::PanelFocus;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

impl Talk<'_, '_> {
    /// Press `code` on the tab, then let the store answer.
    async fn press(&mut self, code: KeyCode) {
        self.canvas.handle_key(key(code));
        self.settle().await;
    }

    /// Type `text` on the input line, then press Enter.
    async fn answer(&mut self, text: &str) {
        for c in text.chars() {
            self.canvas.handle_key(key(KeyCode::Char(c)));
        }
        self.press(KeyCode::Enter).await;
    }

    /// The names the tab lists, in its order.
    fn names(&self) -> Vec<String> {
        self.canvas
            .workflows()
            .iter()
            .map(|row| row.name.clone())
            .collect()
    }

    /// The tab's row named `name`.
    fn row(&self, name: &str) -> aura_ui::events::WorkflowView {
        let rows = self.canvas.workflows();
        rows.iter()
            .find(|row| row.name == name)
            .cloned()
            .expect("listed")
    }

    /// Highlight the row named `name`.
    fn highlight(&mut self, name: &str) {
        let at = self
            .canvas
            .workflows()
            .iter()
            .position(|row| row.name == name)
            .unwrap();
        while self.canvas.selected_workflow() > at {
            self.canvas.handle_key(key(KeyCode::Up));
        }
        while self.canvas.selected_workflow() < at {
            self.canvas.handle_key(key(KeyCode::Down));
        }
    }
}

/// Let the store and the tab talk until `done` holds, at most ten seconds.
async fn until(talk: &mut Talk<'_, '_>, done: impl Fn(&Talk<'_, '_>) -> bool) -> bool {
    let waited = tokio::time::timeout(Duration::from_secs(10), async {
        while !done(talk) {
            talk.settle().await;
            tokio::task::yield_now().await;
        }
    })
    .await;
    waited.is_ok()
}

/// WORKFLOWS in front and focused, listing what the store has.
async fn shown(talk: &mut Talk<'_, '_>) {
    let alt = KeyEvent::new(KeyCode::Char('7'), KeyModifiers::ALT);
    talk.canvas.handle_key(alt);
    while talk.canvas.focus() != PanelFocus::Swarm {
        talk.canvas.handle_key(key(KeyCode::Tab));
    }
    talk.settle().await;
    assert!(talk.canvas.workflows_loaded(), "the store's list came");
}

/// Create, rename, duplicate, enable and delete, each through its key.
async fn every_action(talk: &mut Talk<'_, '_>) {
    talk.press(KeyCode::Char('n')).await;
    talk.answer("lint").await;
    assert!(
        talk.names().contains(&"lint".to_string()),
        "{:?}",
        talk.names()
    );
    let lint = talk.canvas.workflows()[talk.canvas.selected_workflow()].clone();
    assert_eq!(lint.name, "lint", "the new one is highlighted");
    let stored = |talk: &Talk<'_, '_>, id: &str| {
        let store = talk.state.hub.workflows.store.clone().unwrap();
        store.get(&WorkflowId::new(id).unwrap()).unwrap()
    };
    assert!(stored(talk, &lint.id).is_some(), "in the store");

    talk.press(KeyCode::Char('r')).await;
    for _ in 0.."lint".len() {
        talk.canvas.handle_key(key(KeyCode::Backspace));
    }
    talk.answer("style").await;
    assert_eq!(stored(talk, &lint.id).unwrap().name, "style");
    assert!(talk.names().contains(&"style".to_string()));

    talk.highlight("style");
    talk.press(KeyCode::Char('c')).await;
    assert_eq!(talk.names().len(), 3, "a copy: {:?}", talk.names());

    talk.highlight("Notes");
    assert!(!talk.row("Notes").enabled);
    talk.press(KeyCode::Char('e')).await;
    assert!(
        talk.row("Notes").enabled,
        "enabled in the store and the list"
    );
    talk.press(KeyCode::Char('e')).await;
    assert!(!talk.row("Notes").enabled);

    talk.highlight("style");
    talk.press(KeyCode::Char('x')).await;
    talk.answer("y").await;
    assert!(stored(talk, &lint.id).is_none(), "deleted");
    assert!(!talk.names().contains(&"style".to_string()));
}

#[tokio::test]
async fn every_key_reaches_the_store_and_a_run_ending_updates_the_list() {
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
    shown(&mut talk).await;
    assert_eq!(talk.names(), ["Notes"]);
    assert_eq!(talk.row("Notes").nodes, 2, "its two steps");
    every_action(&mut talk).await;

    // A run started from the tab: running while it goes, then its end.
    talk.highlight("Notes");
    talk.press(KeyCode::Char('g')).await;
    // The run records its start on its own task.
    let running = |talk: &Talk<'_, '_>| talk.row("Notes").running;
    assert!(until(&mut talk, running).await, "running");
    for _ in 0..2 {
        run_next_node(&fixture, talk.state, &mut notices, &mut done).await;
        talk.settle().await;
    }
    run_end(talk.state, &id).await;
    let ended = |talk: &Talk<'_, '_>| talk.row("Notes").last_run.is_some();
    assert!(until(&mut talk, ended).await, "the list hears the run end");
    let row = talk.row("Notes");
    assert!(!row.running);
    let last = row.last_run.expect("its last run");
    assert_eq!(last.status, aura_ui::events::WorkflowRunStatus::Ok);
}
