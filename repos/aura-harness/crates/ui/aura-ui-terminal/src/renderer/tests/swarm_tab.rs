//! The SWARM tab in a terminal: the swarm as text, the levels from the
//! top down, with no canvas.

use super::*;
use crate::app::swarm::tests::channel_app;
use crate::app::ChatTab;

#[test]
fn test_a_terminal_lists_main_the_runner_the_active_agents_and_counts_the_archived() {
    let mut app = channel_app();
    app.select_pane_tab(crate::app::PaneTab::Chat(ChatTab::Swarm));
    let rows = render_rows(&mut app, 140);
    let row = |needle: &str| {
        rows.iter()
            .position(|row| row.contains(needle))
            .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")))
    };
    assert!(rows.iter().any(|row| row.contains("SWARM")), "the tab");
    let main = row("MAIN     ●");
    let runner = row("RUNNER   ◐");
    let active = row("ACTIVE   ●");
    let archived = row("ARCHIVED 3");
    assert!(main < runner && runner < active && active < archived);
    assert!(rows[main].contains("main · 0 landed"), "{}", rows[main]);
    assert!(rows[runner].contains("merge-runner · 1 running · 0 queued"));
    assert!(rows[runner + 1].contains("◐ q1 aura/q1"), "its merge");
    assert!(rows[active].contains("coordinator · CO · idle"));
    assert!(rows[active + 1].contains("worker 0 · A0"));
    assert!(rows[archived].contains("3 agents"));
    assert_eq!(app.hosted_canvas(), None, "nothing left for a front end");
}
