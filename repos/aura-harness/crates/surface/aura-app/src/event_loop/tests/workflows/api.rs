//! Workflows kept in the store; every change resends the list.

use super::*;
use aura_ui::events::SaveRejection;

#[tokio::test]
async fn a_new_workflow_is_stored_disabled_and_every_change_resends_the_list() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    ask(
        &mut state,
        &links,
        R::Create {
            name: " Nightly ".into(),
        },
    )
    .await;
    let sent = updates(&mut commands);
    let id = created(&sent);
    assert_eq!(listed(&sent), [("Nightly".to_string(), false)]);

    ask(
        &mut state,
        &links,
        R::Rename {
            id: id.clone(),
            name: "Nightly review".into(),
            description: None,
        },
    )
    .await;
    assert_eq!(
        listed(&updates(&mut commands)),
        [("Nightly review".to_string(), false)]
    );

    ask(&mut state, &links, R::Duplicate(id.clone())).await;
    let names: Vec<String> = listed(&updates(&mut commands))
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert_eq!(names, ["Nightly review", "Nightly review copy"]);

    ask(&mut state, &links, R::Delete(id)).await;
    let names: Vec<String> = listed(&updates(&mut commands))
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert_eq!(names, ["Nightly review copy"]);
}

#[tokio::test]
async fn a_stale_save_is_rejected_with_the_stored_graph() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    ask(
        &mut state,
        &links,
        R::Create {
            name: "Flow".into(),
        },
    )
    .await;
    let id = created(&updates(&mut commands));
    ask(&mut state, &links, R::Open(id.clone())).await;
    let Some(U::SetWorkflow(view)) = updates(&mut commands).into_iter().next() else {
        panic!("no SetWorkflow");
    };
    assert!(
        !view.problems.is_empty(),
        "a lone ignition has no agent yet"
    );
    let graph = view.workflow.graph.clone();

    let save = |base| R::SaveGraph {
        id: id.clone(),
        base_version: WorkflowVersion(base),
        graph: graph.clone(),
    };
    ask(&mut state, &links, save(1)).await;
    let sent = updates(&mut commands);
    assert!(sent.contains(&U::Saved {
        id: id.clone(),
        version: WorkflowVersion(2)
    }));
    ask(&mut state, &links, save(1)).await;
    let sent = updates(&mut commands);
    assert_eq!(
        sent[0],
        U::SaveRejected {
            id: id.clone(),
            reason: SaveRejection::Stale,
            current: WorkflowVersion(2)
        }
    );
    assert!(
        matches!(&sent[1], U::SetWorkflow(stored) if stored.workflow.version == WorkflowVersion(2))
    );
}

#[tokio::test]
async fn a_workflow_that_cant_run_cant_be_enabled_and_runs_wait_for_the_engine() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    ask(
        &mut state,
        &links,
        R::Create {
            name: "Flow".into(),
        },
    )
    .await;
    let id = created(&updates(&mut commands));
    ask(
        &mut state,
        &links,
        R::SetEnabled {
            id: id.clone(),
            enabled: true,
        },
    )
    .await;
    assert!(matches!(
        updates(&mut commands).as_slice(),
        [U::ActionFailed { id: Some(refused), .. }] if *refused == id
    ));
    ask(&mut state, &links, R::RunNow { id, payload: None }).await;
    assert!(matches!(
        updates(&mut commands).as_slice(),
        [U::ActionFailed { .. }]
    ));
}
