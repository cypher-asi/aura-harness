//! The workflow API before the engine: an empty list, the rest refused.

use super::*;
use aura_core_workflows::WorkflowId;
use aura_ui::events::{WorkflowRequest, WorkflowUpdate};

fn updates(commands: &mut mpsc::Receiver<UiCommand>) -> Vec<WorkflowUpdate> {
    drain(commands)
        .into_iter()
        .filter_map(|(_, command)| match command {
            UiCommand::WorkflowUpdate(update) => Some(update),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn the_list_is_empty_and_other_requests_are_refused_by_workflow() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let id = WorkflowId::new("wf-1").unwrap();
    for request in [WorkflowRequest::List, WorkflowRequest::Open(id.clone())] {
        handle_ui_event(&mut state, UiEvent::WorkflowRequest(request), &links).await;
    }
    let sent = updates(&mut commands);
    assert_eq!(sent[0], WorkflowUpdate::SetList(Vec::new()));
    assert!(matches!(
        &sent[1],
        WorkflowUpdate::ActionFailed { id: Some(refused), .. } if *refused == id
    ));
}
