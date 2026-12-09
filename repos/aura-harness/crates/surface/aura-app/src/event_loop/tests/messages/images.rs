//! Image attachments in active and queued turns.
use super::*;

#[tokio::test]
async fn a_pasted_image_goes_to_the_model_as_an_image_block() {
    let (fixture, _commands) = fixture();
    local_uploads(&fixture.hub);
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    let event = message_with_image(first, "[image 1] what is this?", true);
    handle_ui_event(&mut state, event, &links).await;
    let finished = next_done(&mut done).await;
    handle_work_done(&mut state, finished).await;

    let prompt = state.idle[&first]
        .messages
        .iter()
        .find(|m| m.role == aura_model::Role::User)
        .unwrap();
    assert!(matches!(
        prompt.content.as_slice(),
        [
            aura_model::ContentBlock::Image { .. },
            aura_model::ContentBlock::Text { text },
        ] if text.starts_with("[image 1] what is this?\n\nAttached files (in your workspace):\n")
            && text.contains("- [image 1] image.png, 2 B: .aura/uploads/")
    ));
    assert_eq!(
        user_images(&state, first),
        [("image/png".to_string(), "aGk=".to_string())]
    );
}

#[tokio::test]
async fn an_image_for_a_busy_agent_waits_for_the_next_turn() {
    let (fixture, mut commands) = fixture();
    local_uploads(&fixture.hub);
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    handle_ui_event(&mut state, message(first, "slow start", true), &links).await;
    let event = message_with_image(first, "[image 1] and this", false);
    handle_ui_event(&mut state, event, &links).await;
    assert_eq!(state.queued.len(first), 1, "a turn can't take images");

    fixture.gate.add_permits(1);
    let finished = next_done(&mut done).await;
    handle_work_done(&mut state, finished).await;
    let finished = next_done(&mut done).await;
    handle_work_done(&mut state, finished).await;

    let texts = user_texts(&state, first);
    assert_eq!(texts[0], "slow start");
    assert!(texts[1].starts_with("[image 1] and this\n\nAttached files"));
    assert_eq!(user_images(&state, first).len(), 1);
    let shown = drain(&mut commands).into_iter().any(|(_, c)| {
        matches!(c, UiCommand::TurnStarted { prompt: Some(p) } if p.text == "[image 1] and this")
    });
    assert!(
        shown,
        "the chat shows the queued message when its turn starts"
    );
}

/// The app's own upload store, as a desktop with no Vercel Blob token
/// has it: no store injected, no `private-blob.token`, no
/// `BLOB_READ_WRITE_TOKEN`. Before, every message with an image failed
/// here with "Message not sent: private Blob: cannot read ...".
#[tokio::test]
async fn an_image_reaches_the_model_through_the_hub_store_without_a_blob_token() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    let event = message_with_image(first, "[image 1] what is this?", true);
    handle_ui_event(&mut state, event, &links).await;
    let finished = next_done(&mut done).await;
    handle_work_done(&mut state, finished).await;

    assert_eq!(
        user_images(&state, first),
        [("image/png".to_string(), "aGk=".to_string())]
    );
    let commands = drain(&mut commands);
    let refused = commands
        .iter()
        .any(|(_, c)| matches!(c, UiCommand::ShowWarning(w) if w.starts_with("Message not sent")));
    assert!(!refused, "the message was sent");
    let stored = commands.iter().any(|(_, c)| {
        matches!(c, UiCommand::Uploads(aura_ui::events::UploadOutcome::Stored(views)) if views.len() == 1)
    });
    assert!(stored, "the chat is told the image is stored");
}
