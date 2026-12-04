//! A runner's side of a change by hand the hub sends
//! (`POST /v1/queue/act`): the entry is found by the hub's id, else by
//! its branch and head, and the answer names the entry as the hub does.
//! The runner names entries and the hub takes its names, so the two ids
//! differ only for an entry the hub queued while the runner was away,
//! until the next mirror names it.

use super::{ActAnswer, ActRequest, QueueRunner, RunnerError};
use crate::entry::{EntryId, MergeEntry};

impl QueueRunner {
    /// Make `request` on the entry it names, answering in the hub's ids.
    pub(super) async fn act_for_hub(&self, request: &ActRequest) -> Result<ActAnswer, RunnerError> {
        let act = |action: crate::QueueAction| async move {
            let queue = self.queue_for(action.id()).await;
            queue
                .act(action, &request.by)
                .await
                .map_err(|e| RunnerError(e.to_string()))
        };
        let Some((branch, head)) = &request.entry else {
            return act(request.action.clone()).await;
        };
        let hub_id = request.action.id().cloned();
        let mut entries = self.queue.entries().await;
        if let Some(lanes) = &self.lanes {
            entries.extend(lanes.lane_entries(0).await.0);
        }
        let Some(ours) = find(&entries, hub_id.as_ref(), branch, head) else {
            return Ok(Err(crate::Refused(format!(
                "the runner has no entry for {branch} at {}",
                crate::short_sha(head)
            ))));
        };
        let answer = act(request.action.clone().on(ours.clone())).await?;
        Ok(match hub_id {
            Some(hub) if hub != ours => in_hub_terms(answer, &ours, &hub),
            _ => answer,
        })
    }
}

/// The id of the entry the hub means: the one with its id on the same
/// branch, else the newest of the same branch and head.
fn find(
    entries: &[MergeEntry],
    hub_id: Option<&EntryId>,
    branch: &str,
    head: &str,
) -> Option<EntryId> {
    let by_id = hub_id.and_then(|id| {
        entries
            .iter()
            .find(|entry| &entry.id == id && entry.branch == branch)
    });
    by_id
        .or_else(|| {
            entries
                .iter()
                .rev()
                .find(|entry| entry.branch == branch && entry.head == head)
        })
        .map(|entry| entry.id.clone())
}

/// `answer`, with the runner's id `ours` for the entry said as the
/// hub's, `hub`.
fn in_hub_terms(answer: ActAnswer, ours: &EntryId, hub: &EntryId) -> ActAnswer {
    match answer {
        Ok(mut acted) => {
            acted.said = rename_token(&acted.said, ours.as_str(), hub.as_str());
            if let Some(entry) = acted.entry.as_mut().filter(|entry| &entry.id == ours) {
                entry.id = hub.clone();
            }
            Ok(acted)
        }
        Err(refused) => Err(crate::Refused(rename_token(
            &refused.0,
            ours.as_str(),
            hub.as_str(),
        ))),
    }
}

/// `text` with each whole word `from` (not part of a longer word: `q1`
/// is not in `q15`) replaced by `to`.
fn rename_token(text: &str, from: &str, to: &str) -> String {
    if from.is_empty() {
        return text.to_string();
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(from) {
        let (Some(before), Some(after)) = (rest.get(..at), rest.get(at + from.len()..)) else {
            break;
        };
        out.push_str(before);
        let bounded = !out.chars().next_back().is_some_and(is_word)
            && !after.chars().next().is_some_and(is_word);
        out.push_str(if bounded { to } else { from });
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_ids_are_renamed() {
        let cases = [
            ("q15 is under test", "q808 is under test"),
            ("q15 cancelled", "q808 cancelled"),
            ("q150 and q15, then (q15)", "q150 and q808, then (q808)"),
            ("aq15 q15b", "aq15 q15b"),
            ("q15q15", "q15q15"),
            ("nothing", "nothing"),
        ];
        for (text, said) in cases {
            assert_eq!(rename_token(text, "q15", "q808"), said, "{text}");
        }
    }
}
