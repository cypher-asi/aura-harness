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
use crate::event_loop::turns::{inbox_origin, Prompt, Request, Work};
use aura_core_types::{AgentId, PromptOrigin};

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
            topic: prompt.topic.clone(),
            urgent: prompt.urgent,
            origin: Some(prompt.origin.clone()),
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

/// The work `saved` keeps, as it is queued again. A message the user
/// typed is urgent, whatever a file from before urgency says.
pub(super) fn work_of(saved: SavedQueued) -> Work {
    match saved.work {
        SavedWorkKind::Prompt => Work::Prompt {
            prompt: Prompt {
                origin: saved_origin(&saved),
                text: saved.text,
                mentions: saved.mentions,
                attachments: saved.attachments,
                request: request_of(saved.request),
                preamble: saved.preamble,
                topic: saved.topic,
                urgent: saved.urgent || saved.mentions,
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

/// What the overlap heads-up of an earlier build opens with, as it was
/// queued. Overlaps are only chat lines now
/// ([`crate::event_loop::factory::overlap`]).
const OVERLAP_HEADS_UP: &str = "Harness notice:\nHeads-up from the merge queue: your work `";

/// Whether `saved` is an overlap heads-up an earlier build queued, which
/// doesn't come back: it would start a turn about nothing to do.
pub(super) fn is_overlap_heads_up(saved: &SavedQueued) -> bool {
    saved.work == SavedWorkKind::Prompt
        && saved.text.starts_with(OVERLAP_HEADS_UP)
        && saved.text.contains("changes the same files as")
}

/// What a chat says of the `dropped` overlap heads-ups its queue had
/// before the restart ([`is_overlap_heads_up`]).
pub(super) fn dropped_overlaps_note(dropped: usize) -> String {
    format!(
        "{dropped} merge queue overlap heads-up(s) waiting from before the app's restart were \
         dropped: an overlap is only a line in the chat now, with nothing to do about it."
    )
}

/// What a chat says of a queued message that came back from a restart
/// without `dropped` images it could not keep.
pub(super) fn dropped_images_note(dropped: usize) -> String {
    format!(
        "A queued message came back from the app's restart without {dropped} image(s): \
         they could not be kept. Attach them again if the agent needs them."
    )
}

/// Who the prompt `saved` keeps is from: as the file says, else (a file
/// from before origins were kept) the user for a message the user typed,
/// which alone has mentions, and as an inbox prompt reads for the rest.
fn saved_origin(saved: &SavedQueued) -> PromptOrigin {
    match &saved.origin {
        Some(origin) => origin.clone(),
        None if saved.mentions => PromptOrigin::User,
        None => inbox_origin(&saved.text),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn prompt_of(work: Work) -> Prompt {
        match work {
            Work::Prompt { prompt, .. } => prompt,
            _ => panic!("not a prompt"),
        }
    }

    #[test]
    fn a_prompts_origin_survives_a_restart() {
        let agent = AgentId::new([1; 32]);
        let origins = [
            PromptOrigin::User,
            PromptOrigin::Harness,
            PromptOrigin::agent(Some("ab".into()), "COO7", "coordinator"),
        ];
        for origin in origins {
            let work = Work::Prompt {
                prompt: Prompt {
                    origin: origin.clone(),
                    ..Prompt::notice("Harness notice:\nx".to_string())
                },
                shown: false,
            };
            let [saved] = saved_items(&[(agent, &work)]).try_into().unwrap();
            let json = serde_json::to_string(&saved).unwrap();
            let back: SavedQueued = serde_json::from_str(&json).unwrap();
            assert_eq!(prompt_of(work_of(back)).origin, origin);
        }
    }

    #[test]
    fn a_file_from_before_origins_reads_them_from_what_it_keeps() {
        let typed = SavedQueued {
            text: "(inbox message 1 from COO2, coordinator)".to_string(),
            mentions: true,
            ..SavedQueued::default()
        };
        assert_eq!(prompt_of(work_of(typed)).origin, PromptOrigin::User);
        let mail = SavedQueued {
            text: "COO2: Footer\n(inbox message 1 from COO2, coordinator)\n\nGo.".to_string(),
            ..SavedQueued::default()
        };
        assert_eq!(
            prompt_of(work_of(mail)).origin,
            PromptOrigin::agent(None, "COO2", "coordinator")
        );
        let notice = SavedQueued {
            text: "Harness notice:\nDone.".to_string(),
            ..SavedQueued::default()
        };
        assert_eq!(prompt_of(work_of(notice)).origin, PromptOrigin::Harness);
    }
}
