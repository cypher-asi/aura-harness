//! Queued work as the file keeps it, and back: every kind of work, not
//! just inbox messages, so a restart drops none of it unsaid.
//!
//! # Invariant
//!
//! A prompt keeps its attachments as references into the app's upload
//! store, never their bytes. Images a file from before attachments were
//! staged held inline come back counted as dropped, and their message's
//! chat says so ([`dropped_images_note`]).

use super::file::{SavedQueued, SavedRequest, SavedWorkKind};
use crate::event_loop::turns::{Prompt, Request, Work};
use aura_core_types::AgentId;

/// `items`, each agent's queue oldest first, as the file keeps them.
pub(super) fn saved_items(items: &[(AgentId, &Work)]) -> Vec<SavedQueued> {
    items
        .iter()
        .map(|(agent, work)| saved_item(*agent, work))
        .collect()
}

/// `work` of `agent` as the file keeps it.
fn saved_item(agent: AgentId, work: &Work) -> SavedQueued {
    let agent = agent.to_hex();
    match work {
        Work::Prompt { prompt, .. } => SavedQueued {
            agent,
            work: SavedWorkKind::Prompt,
            text: prompt.text.clone(),
            request: saved_request(prompt.request),
            mentions: prompt.mentions,
            preamble: prompt.preamble.clone(),
            attachments: prompt.attachments.clone(),
            ..SavedQueued::default()
        },
        Work::Command { command, cols } => SavedQueued {
            agent,
            work: SavedWorkKind::Command,
            text: command.clone(),
            cols: *cols,
            ..SavedQueued::default()
        },
        Work::Compact { focus } => SavedQueued {
            agent,
            work: SavedWorkKind::Compact,
            argument: focus.clone(),
            ..SavedQueued::default()
        },
        Work::Build { path } => SavedQueued {
            agent,
            work: SavedWorkKind::Build,
            argument: path.clone(),
            ..SavedQueued::default()
        },
    }
}

/// The work `saved` keeps, as it is queued again.
pub(super) fn work_of(saved: SavedQueued) -> Work {
    match saved.work {
        SavedWorkKind::Prompt => Work::Prompt {
            prompt: Prompt {
                text: saved.text,
                mentions: saved.mentions,
                attachments: saved.attachments,
                request: request_of(saved.request),
                preamble: saved.preamble,
            },
            shown: false,
        },
        SavedWorkKind::Command => Work::Command {
            command: saved.text,
            cols: saved.cols,
        },
        SavedWorkKind::Compact => Work::Compact {
            focus: saved.argument,
        },
        SavedWorkKind::Build => Work::Build {
            path: saved.argument,
        },
    }
}

/// What a chat says of a queued message that came back from a restart
/// without `dropped` images it could not keep.
pub(super) fn dropped_images_note(dropped: usize) -> String {
    format!(
        "A queued message came back from the app's restart without {dropped} image(s): \
         they could not be kept. Attach them again if the agent needs them."
    )
}

const fn saved_request(request: Request) -> SavedRequest {
    match request {
        Request::New => SavedRequest::New,
        Request::Build => SavedRequest::Build,
        Request::Resume => SavedRequest::Resume,
    }
}

const fn request_of(request: SavedRequest) -> Request {
    match request {
        SavedRequest::New => Request::New,
        SavedRequest::Build => Request::Build,
        SavedRequest::Resume => Request::Resume,
    }
}
