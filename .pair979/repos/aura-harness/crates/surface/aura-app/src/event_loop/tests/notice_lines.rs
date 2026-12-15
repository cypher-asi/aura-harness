//! A notice shows once in the chat: as its turn's prompt when it starts
//! or waits for a turn, and as its line when it goes into the running
//! turn, which the chat never shows, or has no prompt at all
//! ([`crate::event_loop::notices`]).

use super::gathered_messages::finish;
use super::*;

const SHOWN: &str = "Merge queue: q1 landed: #4 RUS1 aura/a-rus1 (merge 1a2b3c4d)";

/// The merge queue notice of one landing, for `to`.
fn landed(to: AgentId) -> notices::Notice {
    notices::Notice {
        to,
        shown: SHOWN.to_string(),
        prompt: "Merge queue changes since the last notice:\n\
                 - q1 landed: #4 RUS1 aura/a-rus1 (merge 1a2b3c4d)\n\n\
                 Nothing here needs an answer."
            .to_string(),
        inbox: None,
        topic: None,
        urgent: false,
    }
}

/// How many times `agent`'s chat was given `line` as a system line.
fn lines_shown(commands: &mut mpsc::Receiver<UiCommand>, agent: AgentId, line: &str) -> usize {
    let hex = agent.to_hex();
    drain(commands)
        .into_iter()
        .filter(|(to, _)| to.as_deref() == Some(hex.as_str()))
        .filter(|(_, command)| {
            matches!(command, UiCommand::ShowMessage(data)
                if data.role == aura_ui::events::MessageRole::System && data.content == line)
        })
        .count()
}

#[tokio::test]
async fn a_notice_that_starts_a_turn_shows_only_as_its_prompt() {
    let (fixture, mut commands) = fixture();
    let first = fixture.first;
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    notices::handle_notice(&mut state, landed(first)).await;
    fixture.gate.add_permits(10);
    finish(&mut state, &mut done, first).await;

    assert_eq!(
        lines_shown(&mut commands, first, SHOWN),
        0,
        "no second line"
    );
    let texts = user_texts(&state, first);
    assert_eq!(texts.len(), 1, "{texts:?}");
    assert!(texts[0].contains("- q1 landed: #4 RUS1"), "{texts:?}");
}

#[tokio::test]
async fn a_notice_sent_into_the_running_turn_shows_its_line_once() {
    let (fixture, mut commands) = fixture();
    let first = fixture.first;
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    handle_ui_event(&mut state, message(first, "slow start", true), &links).await;
    notices::handle_notice(&mut state, landed(first)).await;
    assert_eq!(state.queued.len(first), 0, "it went into the turn");
    assert_eq!(lines_shown(&mut commands, first, SHOWN), 1);
    fixture.gate.add_permits(10);
    finish(&mut state, &mut done, first).await;
}

#[tokio::test]
async fn a_line_with_no_prompt_still_shows_once() {
    let (fixture, mut commands) = fixture();
    let first = fixture.first;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);

    let line = notices::Notice::line(first, SHOWN.to_string());
    notices::handle_notice(&mut state, line).await;

    assert_eq!(lines_shown(&mut commands, first, SHOWN), 1);
    assert_eq!(state.queued.len(first), 0, "a line starts no turn");
    assert!(!state.hub.is_running(first));
}
