use super::*;

#[tokio::test]
async fn a_deferred_update_is_reported_as_deferred() {
    let (commands, mut shown) = tokio::sync::mpsc::channel(64);
    let ui = AgentUi::new(commands, AgentId::generate());
    let (tx, mut events) = tokio::sync::mpsc::channel(8);
    tx.send(RemoteEvent::Boot(BootEvent::Plan(vec![
        BootStage::CheckVersion,
        BootStage::InstallBuild,
    ])))
    .await
    .unwrap();
    tx.send(RemoteEvent::Boot(BootEvent::Stage {
        stage: BootStage::InstallBuild,
        state: aura_engine_cloud::StageState::Skipped("it runs a turn of its own".into()),
    }))
    .await
    .unwrap();
    tx.send(RemoteEvent::Status(crate::cloud::hub::WAITING.into()))
        .await
        .unwrap();
    tx.send(RemoteEvent::Done(Box::default())).await.unwrap();
    drop(tx);
    forward(
        &ui,
        &mut events,
        &mut TurnExtras::default(),
        &CancellationToken::new(),
    )
    .await;
    let mut summary = None;
    while let Ok(command) = shown.try_recv() {
        let command = match command {
            UiCommand::ForAgent { command, .. } => *command,
            other => other,
        };
        if let UiCommand::Boot {
            update: BootUpdate::End { summary: text, .. },
            ..
        } = command
        {
            summary = Some(text);
        }
    }
    let summary = summary.expect("boot ended");
    assert!(summary.contains("update deferred"), "{summary}");
    assert!(!summary.contains("turn runs on"), "{summary}");
}

#[test]
fn only_restart_recovery_adopts_a_surviving_turn() {
    use crate::event_loop::turns::Prompt;
    assert!(Prompt::restart_resume("carry on".into()).resumes_existing());
    assert!(!Prompt::notice("a command finished".into()).resumes_existing());
    assert!(!Prompt::typed("carry on".into(), Vec::new()).resumes_existing());
    let forged = Prompt {
        topic: Some("restart_resume".into()),
        ..Prompt::typed("carry on".into(), Vec::new())
    };
    assert!(!forged.resumes_existing());
}
