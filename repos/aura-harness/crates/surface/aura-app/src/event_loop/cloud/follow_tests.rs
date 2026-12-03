//! A cloud turn's chat shown from its record: a turn followed after Aura
//! restarted, or one whose stream was attached to again.

use super::forward::{forward, ChatReload, TurnEnd, TurnExtras};
use super::*;
use std::sync::atomic::AtomicUsize;
use tokio::sync::mpsc;

fn chat() -> (AgentUi, mpsc::Receiver<UiCommand>) {
    let (tx, rx) = mpsc::channel(32);
    (AgentUi::new(tx, AgentId::new([7; 32])), rx)
}

fn commands(rx: &mut mpsc::Receiver<UiCommand>) -> Vec<UiCommand> {
    let mut out = Vec::new();
    while let Ok(command) = rx.try_recv() {
        match command {
            UiCommand::ForAgent { command, .. } => out.push(*command),
            other => out.push(other),
        }
    }
    out
}

/// A reload that counts how often it ran, and how often forced.
fn counted() -> (ChatReload, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let count = Arc::new(AtomicUsize::new(0));
    let forced = Arc::new(AtomicUsize::new(0));
    let (seen, seen_forced) = (Arc::clone(&count), Arc::clone(&forced));
    let reload: ChatReload = Box::new(move |force| {
        let seen = Arc::clone(&seen);
        let seen_forced = Arc::clone(&seen_forced);
        Box::pin(async move {
            seen.fetch_add(1, Ordering::SeqCst);
            if force {
                seen_forced.fetch_add(1, Ordering::SeqCst);
            }
        })
    });
    (reload, count, forced)
}

#[tokio::test]
async fn a_stream_that_shows_only_the_end_rebuilds_the_chat_on_each_copy() {
    let (ui, mut rx) = chat();
    let (tx, mut events) = mpsc::channel(8);
    for event in [
        RemoteEvent::Text("half a re".into()),
        RemoteEvent::Status("Reconnecting to the cloud machine".into()),
        RemoteEvent::Copied,
        RemoteEvent::Copied,
        RemoteEvent::Done(Box::default()),
    ] {
        tx.send(event).await.unwrap();
    }
    drop(tx);
    let (reload, reloads, _) = counted();
    let mut extras = TurnExtras {
        reload: Some(reload),
        ..TurnExtras::default()
    };

    let end = forward(&ui, &mut events, &mut extras, &CancellationToken::new()).await;

    assert_eq!(end, TurnEnd::Done);
    assert_eq!(reloads.load(Ordering::SeqCst), 2, "once per copy");
    assert!(extras.from_record, "and once more when the hub is done");
    let sent = commands(&mut rx);
    assert!(
        sent.iter()
            .any(|command| matches!(command, UiCommand::FinishStreaming)),
        "the half reply is closed: {sent:?}"
    );
    assert!(
        !sent
            .iter()
            .any(|command| matches!(command, UiCommand::SetContext(_))),
        "a turn that ended unwatched has no context to show: {sent:?}"
    );
    assert!(matches!(sent.last(), Some(UiCommand::Complete)), "{sent:?}");
}

#[tokio::test]
async fn a_turn_streamed_to_its_end_keeps_its_chat() {
    let (ui, _rx) = chat();
    let (tx, mut events) = mpsc::channel(8);
    tx.send(RemoteEvent::Text("all of it".into()))
        .await
        .unwrap();
    tx.send(RemoteEvent::Done(Box::new(
        aura_core_protocol::SessionUsage {
            estimated_context_tokens: 10,
            ..Default::default()
        },
    )))
    .await
    .unwrap();
    drop(tx);
    let (reload, reloads, _) = counted();
    let mut extras = TurnExtras {
        reload: Some(reload),
        ..TurnExtras::default()
    };

    forward(&ui, &mut events, &mut extras, &CancellationToken::new()).await;

    assert_eq!(reloads.load(Ordering::SeqCst), 0);
    assert!(!extras.from_record);
}

/// Where in `sent` the first command `is` holds of sits.
fn at(sent: &[UiCommand], is: impl Fn(&UiCommand) -> bool) -> usize {
    sent.iter()
        .position(is)
        .unwrap_or_else(|| panic!("not sent: {sent:?}"))
}

#[tokio::test]
async fn a_stream_that_caught_up_shows_the_record_then_streams_live() {
    let (ui, mut rx) = chat();
    let (tx, mut events) = mpsc::channel(8);
    for event in [
        RemoteEvent::Text("half a reply from before the drop".into()),
        RemoteEvent::Copied,
        RemoteEvent::CaughtUp,
        RemoteEvent::Text("the step under way".into()),
        RemoteEvent::Done(Box::default()),
    ] {
        tx.send(event).await.unwrap();
    }
    drop(tx);
    let (reload, reloads, forced) = counted();
    let mut extras = TurnExtras {
        reload: Some(reload),
        ..TurnExtras::default()
    };

    let end = forward(&ui, &mut events, &mut extras, &CancellationToken::new()).await;

    assert_eq!(end, TurnEnd::Done);
    assert_eq!(forced.load(Ordering::SeqCst), 1, "caught up once");
    assert_eq!(
        reloads.load(Ordering::SeqCst),
        2,
        "the copy and the catch-up"
    );
    assert!(extras.from_record, "rebuilt from the record when it ends");
    let sent = commands(&mut rx);
    // The half reply is closed; the live text streams in a block of its own.
    let closed = at(&sent, |c| matches!(c, UiCommand::FinishStreaming));
    let reopened = closed + at(&sent[closed..], |c| matches!(c, UiCommand::StartStreaming));
    let live = at(
        &sent,
        |c| matches!(c, UiCommand::AppendText(t) if t == "the step under way"),
    );
    assert!(closed < reopened && reopened < live, "{sent:?}");
}
