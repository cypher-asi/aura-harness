//! A `create_plan` step in the chat opens its plan wherever it was
//! saved: from a cloud agent's machine, read from there, and from the
//! call when no file holds it.

use super::plan_card::{show_plan, ARGS};
use super::*;
use crate::app::DetailView;
use std::path::PathBuf;

#[test]
fn a_cloud_agents_plan_step_reads_its_plan_from_the_machine() {
    let (tx, mut rx) = mpsc::channel(16);
    let mut app = App::new();
    app.link.event_tx = Some(tx);
    app.process_command(UiCommand::SetSandboxRemote("/workspace".into()));
    while rx.try_recv().is_ok() {}
    let id = show_plan(&mut app, ARGS, true);
    assert!(app.open_tool_step(id));
    let mut asked = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let UiEvent::ReadSandboxFile(file) = event {
            asked.push(file);
        }
    }
    let plan = PathBuf::from("/workspace/.aura/plans/gone.plan.md");
    assert_eq!(asked, [plan], "not its output as a log");
}

#[test]
fn a_plan_step_no_file_holds_opens_the_plan_from_the_call() {
    let mut app = App::new();
    let id = show_plan(&mut app, ARGS, true);
    assert!(app.open_tool_step(id));
    assert!(matches!(
        app.detail_view(),
        Some(DetailView::Plan(doc)) if doc.title == "Scale aura to thousands of agents"
    ));
}
