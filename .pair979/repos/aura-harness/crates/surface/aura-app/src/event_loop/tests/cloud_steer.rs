//! Harness notices sent into a cloud turn that its model never saw run
//! next, oldest first, once the turn ends ([`cloud::steer`]).

use super::gathered_messages::finish;
use super::*;
use crate::event_loop::steering::SteerSource;

#[tokio::test]
async fn notices_a_cloud_turn_never_took_run_next_oldest_first() {
    let (fixture, _commands) = fixture();
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let label = SteerSource::Harness.prefix();
    for text in ["Seen.", "First missed.", "Second missed."] {
        state.cloud.note_steered(
            member,
            SteerSource::Harness,
            format!("{label}{text}"),
            text.to_string(),
        );
    }

    subagents::lock(&state.hub.cloud_turns).insert(member);
    let taken = format!("Fix the build.\n\n{label}Seen.");
    let outcome = cloud::TurnOutcome {
        failure: None,
        messages: Some(vec![aura_model::Message::user(taken)]),
        said: None,
    };
    cloud::handle_ended(&mut state, cloud::Ended::Turn(member, Some(outcome))).await;
    fixture.gate.add_permits(10);
    finish(&mut state, &mut done, member).await;

    let texts = user_texts(&state, member).join("\n");
    let first = texts.find("First missed.").expect("the first one runs");
    let second = texts.find("Second missed.").expect("and the second");
    assert!(first < second, "oldest first: {texts}");
    assert!(!texts.contains("Seen."), "the turn took that one: {texts}");
}

/// A message the user sent now into a cloud turn is in the chat already;
/// when the turn never took it, it runs next without showing again.
#[tokio::test]
async fn a_user_message_a_cloud_turn_never_took_runs_next_shown_once() {
    let (fixture, mut commands) = fixture();
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let text = "Also the header.";
    let wrapped = format!("{}{text}", SteerSource::User.prefix());
    state
        .cloud
        .note_steered(member, SteerSource::User, wrapped, text.to_string());

    subagents::lock(&state.hub.cloud_turns).insert(member);
    let outcome = cloud::TurnOutcome {
        failure: None,
        messages: Some(vec![aura_model::Message::user("Fix the build.")]),
        said: None,
    };
    cloud::handle_ended(&mut state, cloud::Ended::Turn(member, Some(outcome))).await;
    fixture.gate.add_permits(10);
    finish(&mut state, &mut done, member).await;

    assert!(user_texts(&state, member).join("\n").contains(text));
    let hex = member.to_hex();
    let shown_again = drain(&mut commands).into_iter().any(|(to, c)| {
        to.as_deref() == Some(hex.as_str())
            && matches!(c, UiCommand::TurnStarted { prompt: Some(_) })
    });
    assert!(!shown_again, "the chat shows it once");
}
