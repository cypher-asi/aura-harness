//! The user message the model gets for a prompt.

use super::*;
use crate::event_loop::uploads::deliver_local;

/// Start checkpointing the files the turn answering `text` changes.
pub(in crate::event_loop) fn begin_files(session: &AgentSession, text: &str) {
    if let Some(files) = &session.file_checkpoints {
        files.begin_turn(
            session.agent_id(),
            session.started_ms,
            session.messages.len(),
            text,
        );
    }
}

/// The user message the model gets for `prompt`: its images, then its
/// text with the mentioned files from the agent's workspace appended,
/// and the note on its attachments, which are put in the workspace from
/// `uploads`.
pub(in crate::event_loop) async fn model_message(
    session: &AgentSession,
    prompt: Prompt,
    uploads: &UploadStore,
) -> Message {
    let Prompt {
        text,
        mentions,
        attachments,
        preamble,
        ..
    } = prompt;
    let workspace = session.kernel.agent_workspace();
    let text = if mentions && !mentioned_paths(&text).is_empty() {
        let expanded = expand_mentions_in(workspace.clone(), text).await;
        if !expanded.attached.is_empty() {
            info!(files = ?expanded.attached, "Attached mentioned files");
        }
        expanded.text
    } else {
        text
    };
    let text = match preamble {
        Some(preamble) => format!("{preamble}\n\n{text}"),
        None => text,
    };
    if attachments.is_empty() {
        return Message::user(text);
    }
    let mut delivered = deliver_local(uploads, &workspace, &attachments).await;
    if let Err(why) = crate::event_loop::uploads::authorize_delivery(
        uploads,
        session.agent_id(),
        &delivered.placed,
    )
    .await
    {
        delivered.failed.push(("Forwarding permission".into(), why));
    }
    info!(
        placed = delivered.placed.len(),
        images = delivered.images.len(),
        failed = delivered.failed.len(),
        "Delivered attachments"
    );
    let text = delivered.text(&text);
    // Anthropic advises putting images before the text that refers to them.
    let mut content = delivered.images;
    content.push(ContentBlock::Text { text });
    Message::new(Role::User, content)
}
