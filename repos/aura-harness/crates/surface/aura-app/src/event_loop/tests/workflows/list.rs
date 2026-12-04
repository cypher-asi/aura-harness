//! The WORKFLOWS tab against the real workflows store: each row menu
//! item's request is answered by the store, and the list the store sends
//! back is what the tab shows, including when a run ends.

use super::canvas::{ui, Talk};
use super::*;
use aura_ui_terminal::Theme;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{backend::TestBackend, buffer::Buffer, Terminal};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

/// The leftmost cell where `text` is drawn: a list row's rather than the
/// bar naming the open workflow.
fn cell_of(buffer: &Buffer, text: &str) -> Option<(u16, u16)> {
    let needle: Vec<String> = text.chars().map(String::from).collect();
    let n = u16::try_from(needle.len()).ok()?;
    let area = buffer.area;
    (0..area.height)
        .flat_map(|y| (0..area.width.saturating_sub(n)).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            needle
                .iter()
                .zip(x..)
                .all(|(c, cx)| buffer[(cx, y)].symbol() == c)
        })
        .min_by_key(|&(x, _)| x)
}

impl Talk<'_, '_> {
    /// Press `code`, then let the store answer.
    async fn press(&mut self, code: KeyCode) {
        self.canvas.handle_key(key(code));
        self.settle().await;
    }

    /// Type `text` on the prompt, then press Enter.
    async fn answer(&mut self, text: &str) {
        for c in text.chars() {
            self.canvas.handle_key(key(KeyCode::Char(c)));
        }
        self.press(KeyCode::Enter).await;
    }

    /// Draw a frame, so what is clicked is where it was drawn, and press
    /// and let go of `button` on `text`.
    fn click(&mut self, text: &str, button: MouseButton) {
        let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
        let theme = Theme::cyber();
        terminal
            .draw(|frame| aura_ui_terminal::render(frame, &mut self.canvas, &theme))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let (column, row) = cell_of(buffer, text).unwrap_or_else(|| panic!("{text:?} is drawn"));
        for kind in [MouseEventKind::Down(button), MouseEventKind::Up(button)] {
            self.canvas.handle_mouse(MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            });
        }
    }

    /// Draw a frame, then press and let go of the left button on the `+`
    /// at the end of the search row, which makes a new workflow.
    fn click_add(&mut self) {
        let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
        let theme = Theme::cyber();
        terminal
            .draw(|frame| aura_ui_terminal::render(frame, &mut self.canvas, &theme))
            .unwrap();
        let (column, row) = self
            .canvas
            .list_search_add_cell()
            .expect("the search row's + is drawn");
        for kind in [
            MouseEventKind::Down(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            self.canvas.handle_mouse(MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            });
        }
    }

    /// Right-click the row named `name` and click `item` on its menu,
    /// then let the store answer.
    async fn pick(&mut self, name: &str, item: &str) {
        self.click(name, MouseButton::Right);
        self.click(item, MouseButton::Left);
        self.settle().await;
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

/// WORKFLOWS in front, listing what the store has.
async fn shown(talk: &mut Talk<'_, '_>) {
    let alt = KeyEvent::new(KeyCode::Char('7'), KeyModifiers::ALT);
    talk.canvas.handle_key(alt);
    talk.settle().await;
    assert!(talk.canvas.workflows_loaded(), "the store's list came");
}

/// Create, rename, duplicate, turn on and off, and delete, each through
/// the search row's "+" or a row's menu.
async fn every_action(talk: &mut Talk<'_, '_>) {
    talk.click_add();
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

    talk.pick("lint", "Rename").await;
    for _ in 0.."lint".len() {
        talk.canvas.handle_key(key(KeyCode::Backspace));
    }
    talk.answer("style").await;
    assert_eq!(stored(talk, &lint.id).unwrap().name, "style");
    assert!(talk.names().contains(&"style".to_string()));

    talk.pick("style", "Duplicate").await;
    assert_eq!(talk.names().len(), 3, "a copy: {:?}", talk.names());

    assert!(!talk.row("Notes").enabled);
    talk.pick("Notes", "Turn on").await;
    assert!(
        talk.row("Notes").enabled,
        "enabled in the store and the list"
    );
    talk.pick("Notes", "Turn off").await;
    assert!(!talk.row("Notes").enabled);

    talk.pick("style", "Delete").await;
    talk.answer("y").await;
    assert!(stored(talk, &lint.id).is_none(), "deleted");
    assert!(!talk.names().contains(&"style".to_string()));
}

#[tokio::test]
async fn every_menu_item_reaches_the_store_and_a_run_ending_updates_the_list() {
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
    talk.pick("Notes", "Run now").await;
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
