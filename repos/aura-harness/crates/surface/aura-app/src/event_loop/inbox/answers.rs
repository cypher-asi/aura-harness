//! What an agent was asked, answered when the turn that saw it ends:
//! with the agent's last words, or with why its work stopped and what it
//! said before.

use super::*;

/// Longest reply, in characters.
const REPLY_CHARS: usize = 6000;

/// Longest last report `list_agents` and `get_agent_state` show, in
/// characters.
const REPORT_CHARS: usize = 300;

/// Longest reason a reply gives for work that stopped, in characters:
/// room for a failed build's first compiler errors.
const STOPPED_CHARS: usize = 1200;

/// After `agent_id`'s work ended well: answer what it was asked
/// ([`answer_seen`]).
pub(in crate::event_loop) fn answer(state: &LoopState<'_>, agent_id: AgentId) {
    if let Some(session) = state.idle.get(&agent_id) {
        answer_seen(&state.hub, agent_id, &session.messages);
    }
}

/// After `agent_id`'s work failed or was stopped, `why`: tell the senders
/// of what it was asked that no answer is coming ([`give_up_seen`]).
pub(in crate::event_loop) fn give_up(state: &LoopState<'_>, agent_id: AgentId, why: &str) {
    let messages = state
        .idle
        .get(&agent_id)
        .map(|session| session.messages.as_slice());
    give_up_seen(&state.hub, agent_id, messages, why);
}

/// Answer each request `agent_id` owes that the turn which ended well
/// with `messages`, its conversation, answers ([`take_answered`]), with
/// the last thing it said. Requests no turn has started on stay owed.
pub(crate) fn answer_seen(hub: &Arc<AgentHub>, agent_id: AgentId, messages: &[Message]) {
    answer_turn(hub, agent_id, messages, None);
}

/// [`answer_seen`] for a cloud turn, whose reply streamed here as `said`
/// (its last text, after its last tool call): those are its last words,
/// whatever the copy of its conversation, which can be the one an
/// earlier turn left when this turn's copy failed, holds. A turn that
/// answers several senders gives each its own part ([`super::parts`]),
/// and a follow-up the report on the work it followed up covers gets no
/// reply of its own ([`super::follow_up::covered`]). A finished
/// assignment's report also opens with what is posted in the channel
/// under the agent's name ([`channels::surface::result_post`]), which its
/// reply quotes so its sender doesn't repeat it.
pub(crate) fn answer_turn(
    hub: &Arc<AgentHub>,
    agent_id: AgentId,
    messages: &[Message],
    said: Option<&str>,
) {
    let streamed = said.filter(|said| !said.trim().is_empty());
    let answered = super::follow_up::covered(take_answered(hub, agent_id, messages));
    let codes = super::parts::sender_codes(hub, &answered);
    for (owed, at) in answered {
        let said = streamed
            .map(str::to_string)
            .or_else(|| words_since(messages, at))
            .unwrap_or_else(|| "(finished without a word)".to_string());
        let said = super::parts::part_for(&said, owed.from, &codes).unwrap_or(said);
        let pushed = pushed_since(messages, at);
        let posted = (owed.kind == InboxKind::Assignment)
            .then(|| channels::surface::result_post(hub, agent_id, &said))
            .flatten();
        reply(
            hub,
            agent_id,
            &owed,
            (Outcome::Done(pushed.as_deref()), posted.as_deref()),
            &said,
        );
    }
}

/// Tell the senders of the requests `agent_id` owes that no answer is
/// coming, its work having stopped `why`: those whose messages are in
/// `messages`, its conversation, else (without one) the oldest, which
/// was the one that ran. Each reply carries the last thing the agent
/// said after the request, so work done before the stop isn't lost.
pub(crate) fn give_up_seen(
    hub: &AgentHub,
    agent_id: AgentId,
    messages: Option<&[Message]>,
    why: &str,
) {
    let dropped: Vec<(Owed, Option<String>)> = match messages {
        Some(messages) => take_answered(hub, agent_id, messages)
            .into_iter()
            .map(|(owed, at)| (owed, words_since(messages, at)))
            .collect(),
        None => take_oldest(hub, agent_id)
            .into_iter()
            .map(|owed| (owed, None))
            .collect(),
    };
    let why = capped(why, STOPPED_CHARS);
    tell_stopped(hub, agent_id, dropped, &why);
}

/// One stopped reply per sender, listing every request it was owed.
/// A failed turn that owed several reports used to wake the sender once
/// per report.
struct StoppedGroup {
    from: AgentId,
    items: Vec<(Owed, Option<String>)>,
}

fn tell_stopped(
    hub: &AgentHub,
    agent_id: AgentId,
    dropped: Vec<(Owed, Option<String>)>,
    why: &str,
) {
    let mut groups: Vec<StoppedGroup> = Vec::new();
    for item in dropped {
        let from = item.0.from;
        if let Some(group) = groups.iter_mut().find(|group| group.from == from) {
            group.items.push(item);
        } else {
            groups.push(StoppedGroup {
                from,
                items: vec![item],
            });
        }
    }
    for group in groups {
        let items = group.items;
        if items.len() == 1 {
            let (owed, said) = &items[0];
            reply(
                hub,
                agent_id,
                owed,
                (Outcome::Stopped, None),
                &stopped(why, said.as_deref()),
            );
            continue;
        }
        let said_last = items.iter().find_map(|(_, said)| said.as_deref());
        let mut body = stopped(why, said_last);
        body.push_str("\n\nThis covers every request it still owed:\n");
        for (owed, _) in &items {
            body.push_str(&format!("- {}\n", owed.subject));
        }
        reply(hub, agent_id, &items[0].0, (Outcome::Stopped, None), &body);
    }
}

/// Tell the sender of every request `agent_id` owes that no answer is
/// coming, its work having stopped `why` before any of it ran. Work its
/// sender took back is dropped without a word: the sender knows.
pub(crate) fn give_up_all(hub: &AgentHub, agent_id: AgentId, why: &str) {
    let why = capped(why, STOPPED_CHARS);
    let owed = lock(&hub.inbox.state)
        .owed
        .remove(&agent_id)
        .unwrap_or_default();
    let dropped = owed
        .into_iter()
        .filter(|owed| !owed.withdrawn)
        .map(|owed| (owed, None))
        .collect();
    tell_stopped(hub, agent_id, dropped, &why);
}

/// Tell the senders of `owed`, requests `agent_id` owed, that no answer
/// is coming, `why`, nothing of them having run. Work its sender took
/// back is dropped without a word: the sender knows.
pub(super) fn give_up_owed(hub: &AgentHub, agent_id: AgentId, owed: &[Owed], why: &str) {
    let why = capped(why, STOPPED_CHARS);
    let dropped = owed
        .iter()
        .filter(|owed| !owed.withdrawn)
        .cloned()
        .map(|owed| (owed, None))
        .collect();
    tell_stopped(hub, agent_id, dropped, &why);
}

/// Why an archived agent's owed work won't be answered.
pub(crate) const ARCHIVED: &str = "the agent was archived";

/// After `agent_id`'s turn ended: when it was archived meanwhile, give up
/// what it still owes ([`give_up_all`]), its queued work having been
/// dropped.
pub(crate) fn give_up_if_archived(hub: &AgentHub, agent_id: AgentId) {
    let archived = lock(&hub.registry)
        .find(agent_id)
        .is_some_and(|agent| agent.archived);
    if archived {
        give_up_all(hub, agent_id, ARCHIVED);
    }
}

/// The reply of work that stopped `why`, having said `said` last.
fn stopped(why: &str, said: Option<&str>) -> String {
    match said {
        Some(said) => {
            format!("Stopped before finishing: {why}\n\nWhat it said last:\n{said}")
        }
        None => format!("Stopped before finishing: {why}"),
    }
}

/// Take the requests `agent_id` owes that its turn ending with
/// `messages` answers, each with where its message is, if it is still
/// there: those a turn started on ([`super::take_up`]), and those whose
/// message is in `messages`. A taken one's message may be gone: a
/// compaction summarizes older messages away, and a cloud turn's copy
/// may be an earlier turn's. While the agent's plan waits for the user's
/// review, the assignment it plans stays owed: its build, or its cancel,
/// answers it.
fn take_answered(
    hub: &AgentHub,
    agent_id: AgentId,
    messages: &[Message],
) -> Vec<(Owed, Option<usize>)> {
    let reviewing =
        hub.factory_flows.stage(agent_id) == Some(crate::event_loop::factory::Stage::Reviewing);
    let mut state = lock(&hub.inbox.state);
    let Some(owed) = state.owed.get_mut(&agent_id) else {
        return Vec::new();
    };
    let mut seen = Vec::new();
    owed.retain(|request| {
        if reviewing && request.kind == InboxKind::Assignment {
            return true;
        }
        let at = asked_at(messages, &inbox::marker(request.kind, &request.id));
        if at.is_none() && !request.taken {
            return true;
        }
        seen.push((request.clone(), at));
        false
    });
    if owed.is_empty() {
        state.owed.remove(&agent_id);
    }
    seen
}

/// Take the oldest request `agent_id` owes.
fn take_oldest(hub: &AgentHub, agent_id: AgentId) -> Option<Owed> {
    let mut state = lock(&hub.inbox.state);
    let owed = state.owed.get_mut(&agent_id)?;
    // One taken back never started, so it isn't the one that ran.
    let oldest = owed
        .iter()
        .position(|request| !request.withdrawn)
        .map(|at| owed.remove(at));
    if owed.is_empty() {
        state.owed.remove(&agent_id);
    }
    oldest
}

/// Where the user message carrying `marker` is in `messages`.
fn asked_at(messages: &[Message], marker: &str) -> Option<usize> {
    messages
        .iter()
        .rposition(|m| m.role == Role::User && m.text_content().contains(marker))
}

/// The last thing the model said after its request's message at `at`,
/// else (the message is gone) after the turn's last prompt: never what
/// an earlier turn said.
fn words_since(messages: &[Message], at: Option<usize>) -> Option<String> {
    let from = at.or_else(|| last_prompt_at(messages))?;
    messages.get(from + 1..).and_then(last_words)
}

/// Where the last user message with text is in `messages`: the prompt
/// the turn worked on last (tool results carry no text).
fn last_prompt_at(messages: &[Message]) -> Option<usize> {
    messages
        .iter()
        .rposition(|m| m.role == Role::User && !m.text_content().trim().is_empty())
}

/// The last thing the model said in `messages`, if anything.
fn last_words(messages: &[Message]) -> Option<String> {
    messages
        .iter()
        .rev()
        .filter(|m| m.role == Role::Assistant)
        .map(Message::text_content)
        .find(|text| !text.trim().is_empty())
}

/// Branches the push tools pushed in `messages` since the request's
/// message at `at`; `None` when its message is gone (summarised away, or
/// not in a cloud turn's copy), so what was pushed can't be read.
fn pushed_since(messages: &[Message], at: Option<usize>) -> Option<Vec<String>> {
    let pushes = super::super::factory::turn::pushes_from(messages, at?);
    Some(pushes.into_iter().map(|push| push.branch).collect())
}

/// How the work a reply answers ended.
#[derive(Clone, Copy)]
pub(super) enum Outcome<'a> {
    /// Finished, having pushed these branches in its conversation (more
    /// may be on the request, [`Owed::pushes`]); `None` when they can't be
    /// read there
    Done(Option<&'a [String]>),
    /// Stopped before it finished
    Stopped,
    /// The user cancelled it before any of it was built
    Cancelled,
}

/// Send `agent_id`'s answer `said` to `owed`, ending as `outcome`, closing
/// the sender's todo when it named one. A finished one's report names the
/// branches the agent pushed since its last reply: the todo is done, and
/// a real failure of their merge reopens it. What was `posted` in the
/// channel for it comes first ([`posted_line`]), so the reader knows,
/// before the report, what the channel has already.
pub(super) fn reply(
    hub: &AgentHub,
    agent_id: AgentId,
    owed: &Owed,
    (outcome, posted): (Outcome<'_>, Option<&str>),
    said: &str,
) {
    let (ok, pushed) = reported(owed, outcome);
    let (from, to) = {
        let registry = lock(&hub.registry);
        (
            registry.find(agent_id).map(Named::of),
            registry.find(owed.from).map(Named::of),
        )
    };
    let (Some(from), Some(to)) = (from, to) else {
        warn!(agent = %agent_id.to_hex(), "An inbox reply's agents are gone; not sent");
        return;
    };
    let id = new_id();
    let header = inbox::header(
        InboxKind::Reply,
        &id,
        from.short(),
        &from.name,
        &owed.subject,
    );
    let posted = posted.map(|posted| posted_line(from.short(), posted));
    let mut prompt = format!("{header}\n\n{}", reply_body(posted, said));
    if owed.kind == InboxKind::Request && !to.answers() {
        prompt.push_str(&format!("\nAnswer to request {}", owed.id));
    }
    if let Some(todo) = &owed.todo {
        prompt.push('\n');
        let line = match outcome {
            Outcome::Cancelled => aura_exec_tools::todo::task_cancelled_line(todo),
            _ => task_report_line(todo, ok, pushed.as_deref()),
        };
        prompt.push_str(&line);
    }
    note_report(&hub.inbox, agent_id, owed, (ok, said));
    hub.post_mail(mail_view(
        InboxKind::Reply,
        &owed.thread,
        &owed.subject,
        (&from, &to),
        said,
    ));
    let notice = Notice {
        to: owed.from,
        shown: shown(&header),
        prompt,
        inbox: Some(InboxKind::Reply),
        topic: None,
        urgent: false,
    };
    if super::saved::send(hub, notice).is_err() {
        warn!(agent = %agent_id.to_hex(), "Inbox reply after the event loop ended; dropped");
    }
}

/// Keep `agent_id`'s last report on `owed`: whether it finished (`ok`) and
/// what it `said`. A finished assignment stays its task, done, for its
/// row and card in MEMBERS ([`Inbox::finished_tasks`]); a stopped one
/// leaves it none.
fn note_report(inbox: &Inbox, agent_id: AgentId, owed: &Owed, (ok, said): (bool, &str)) {
    let mut state = lock(&inbox.state);
    state
        .reports
        .insert(agent_id, (ok, capped(said, REPORT_CHARS)));
    if owed.kind != InboxKind::Assignment {
        return;
    }
    if ok {
        let task = (owed.subject.clone(), owed.brief.clone());
        state.finished.insert(agent_id, task);
    } else {
        state.finished.remove(&agent_id);
    }
}

/// A reply's words: the line on what was `posted` in the channel, if
/// anything was, then what the agent `said`, capped.
fn reply_body(posted: Option<String>, said: &str) -> String {
    let said = capped(said, REPLY_CHARS);
    let body = match posted {
        Some(posted) => format!("{posted}\n\n{said}"),
        None => said,
    };
    // The agent's words: a line that opens like the harness's framing is
    // quoted ([`inbox::quote_body`]).
    inbox::quote_body(&body)
}

/// The line telling a reply's reader what was posted in the channel under
/// `who`, its sender, so it isn't said there twice.
pub(crate) fn posted_line(who: &str, posted: &str) -> String {
    format!("Posted in the channel under {who}: \"{posted}\" Don't repeat it there.")
}

/// Whether `outcome` is a finished one, and the branches its report on
/// `owed` names: those noted on it and those `outcome` saw, known only
/// when both are ([`Owed::pushes`], [`pushed_since`]); `None` else, so
/// the report alone can't prove the work done.
fn reported(owed: &Owed, outcome: Outcome<'_>) -> (bool, Option<Vec<String>>) {
    let Outcome::Done(seen) = outcome else {
        return (false, Some(Vec::new()));
    };
    let (Some(noted), Some(seen)) = (&owed.pushes, seen) else {
        return (true, None);
    };
    let mut pushed = noted.clone();
    for branch in seen {
        if !pushed.contains(branch) {
            pushed.push(branch.clone());
        }
    }
    (true, Some(pushed))
}

/// `text` trimmed and cut to `max` characters, marked when cut.
pub(super) fn capped(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    format!("{cut}… [cut at {max} characters]")
}
