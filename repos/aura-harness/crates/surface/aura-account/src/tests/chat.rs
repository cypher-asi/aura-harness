use super::*;
use aura_client::{composer::Preference, PlanDecision, PlanReviewView};
use aura_ui::events::{MessageData, MessageRole, SessionAction, ToolData};

#[tokio::test]
#[allow(clippy::too_many_lines)] // One two-device scenario covers independent preferences and a stale plan.
async fn settings_and_plan_reviews_use_the_selected_agent_and_preserve_drafts() {
    let dir = tempfile::tempdir().unwrap();
    let (client, svc, mut events, task) = instance(&dir).await;
    let draft = cmd(Action::SaveDraft {
        text: "still typing".into(),
        version: 0,
        uploads: vec![],
    });
    client.command("desktop", &draft).await.unwrap();
    client
        .command(
            "phone",
            &cmd(Action::Configure(Preference::Thinking("high".into()))),
        )
        .await
        .unwrap();
    assert!(
        matches!(events.recv().await,Some(UiEvent::SessionControl(agent,SessionAction::Thinking(Some(level)))) if agent=="alpha" && level=="high")
    );
    assert_eq!(
        client
            .snapshot("desktop", None)
            .await
            .unwrap()
            .unwrap()
            .account
            .agents["alpha"]
            .draft
            .text,
        "still typing"
    );
    svc.state.send_modify(|s| {
        s.account.channels.push(aura_client::ChannelSummary {
            id: "eng".into(),
            coordinator_id: "alpha".into(),
            ..Default::default()
        });
        s.account.reviews.insert(
            "eng".into(),
            vec![PlanReviewView {
                member: "planner".into(),
                at_ms: 1,
                text: "original".into(),
                ..Default::default()
            }],
        );
    });
    let review = |expected: &str| {
        cmd(Action::ReviewPlan {
            channel: "eng".into(),
            member: "planner".into(),
            at_ms: 1,
            expected_text: expected.into(),
            decision: PlanDecision::Proceed {
                edited: Some("edited on phone".into()),
            },
        })
    };
    assert!(client.command("phone", &review("outdated")).await.is_err());
    client.command("phone", &review("original")).await.unwrap();
    assert!(
        matches!(events.recv().await,Some(UiEvent::ReviewPlan(answer)) if answer.member=="planner" && answer.coordinator=="alpha" && matches!(&answer.decision,PlanDecision::Proceed{edited:Some(text)} if text=="edited on phone"))
    );
    task.abort();
}

#[test]
fn interleaved_tool_results_and_usage_survive_the_wire() {
    use aura_ui::UiCommand;
    let mut account = Account::default();
    let mut focus = "alpha".to_owned();
    let mut send = |c| projection::apply(&mut account, &mut focus, c);
    for id in ["first", "second"] {
        send(UiCommand::ShowTool(ToolData {
            id: id.into(),
            name: id.into(),
            args: "{}".into(),
        }));
    }
    send(UiCommand::CompleteTool {
        id: "first".into(),
        result: "finished first".into(),
        success: true,
    });
    send(UiCommand::ShowMessage(MessageData::new(
        MessageRole::Assistant,
        "Done.",
    )));
    send(UiCommand::SetReplyModel {
        model: "model-a".into(),
        usage: None,
        sources: vec![],
    });
    assert!(!send(UiCommand::ShowMessage(MessageData::new(
        MessageRole::System,
        "private host notice"
    ))));
    let account: Account = serde_json::from_slice(&serde_json::to_vec(&account).unwrap()).unwrap();
    let rows = &account.agents["alpha"].messages;
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].text, "finished first");
    assert_eq!(rows[1].text, "{}");
    assert_eq!(
        rows[2].detail.as_ref().unwrap().model.as_deref(),
        Some("model-a")
    );
}

#[test]
fn inline_plan_is_scoped_with_desktop_syntax() {
    use aura_client::composer::submission;
    let plan = "check /PLAN the app";
    assert!(
        matches!(submission("alpha",plan.into(),vec![],false).unwrap(),UiEvent::SessionControl(id,SessionAction::Plan(text,_)) if id=="alpha" && text=="check the app")
    );
    assert!(
        matches!(submission("beta",plan.into(),vec![],true).unwrap(),UiEvent::PlanInChannel{agent_id,text,..} if agent_id=="beta" && text=="check the app")
    );
    for invalid in ["/rewind 0", "/resume 0", "/thinking unknown"] {
        assert!(submission("alpha", invalid.into(), vec![], false).is_err());
    }
}
