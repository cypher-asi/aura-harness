//! How an inbox message reaches an agent whose turn is running
//! ([`DeliveryMode`]): added to the running turn at its next step
//! (inject), stopping that turn to start again on it (interrupt), or
//! waiting in the agent's queue until the turn ends (queue).
//!
//! The sender picks the mode per message (`send_to_agent`'s and
//! `assign`'s `delivery`). Left out, a message that follows up the work
//! its recipient is doing for the sender is injected, and anything else
//! is queued ([`default_mode`]). An agent that isn't working starts on the
//! message at once, whatever the mode. See `docs/follow-ups.md`.
//!
//! # Invariants
//!
//! * The mode is settled under the inbox's lock as the message is filed,
//!   and kept by message id until the loop delivers it ([`take_mode`]); a
//!   restart forgets it, so mail sent again from the outbox is queued.
//! * Injected text enters the turn's conversation only through the agent
//!   loop's input drain, which is atomic with cancellation: a message the
//!   model never saw runs next, at the front of the queue, and stays in
//!   the saved outbox until its turn ends ([`super::saved::turn_ended`]).
//! * Interrupt stops the turn as sending queued work now does
//!   ([`crate::event_loop::delivery::stop_turn`]): what the turn owes
//!   waits for the next turn that ends well, and the software factory's
//!   flow stays where it was.

use super::*;
use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::delivery::{steer, stop_turn};
use crate::event_loop::handlers::system_message;
use crate::event_loop::steering::SteerSource;

/// What a member's chat adds to the line of a follow-up injected into its
/// running turn.
pub(super) const INJECTED: &str = "added to the running turn";

/// What it adds when the running turn could no longer take it.
pub(super) const INJECT_MISSED: &str =
    "its turn couldn't take it now, so it waits for the turn to end";

/// What it adds when the follow-up stopped the running turn.
pub(super) const INTERRUPTED: &str = "stopped the running turn to run this now";

/// The line the turn an interrupting follow-up starts opens with.
pub(crate) const INTERRUPT_LABEL: &str =
    "Your last turn was stopped so you read this follow-up first:\n";

/// How a message of `kind` from `from`, in `thread`, for the sender's
/// todo `todo`, reaches its recipient, which owes `owed`, when the sender
/// didn't say: injected when it follows up work the recipient has started
/// on for `from` (a request or assignment of its that a turn took up, not
/// taken back), in the same thread (the same subject) or for the same
/// todo; else queued. A `fresh` assignment starts a new conversation, so
/// it is always queued.
pub(super) fn default_mode(
    owed: &[Owed],
    from: AgentId,
    kind: InboxKind,
    (thread, todo): (&str, Option<&str>),
    fresh: bool,
) -> DeliveryMode {
    if fresh || kind == InboxKind::Reply {
        return DeliveryMode::Queue;
    }
    let same_task = |owed: &Owed| {
        owed.thread == thread || todo.is_some_and(|todo| owed.todo.as_deref() == Some(todo))
    };
    let follows_up = owed
        .iter()
        .any(|owed| owed.from == from && owed.taken && !owed.withdrawn && same_task(owed));
    if follows_up {
        DeliveryMode::Inject
    } else {
        DeliveryMode::Queue
    }
}

/// Under the inbox's lock, `state`: settle how message `id` reaches `to`
/// when it is busy, as `decide` says from what `to` owes, and keep it
/// unless it simply waits in the queue. Returns the mode.
pub(super) fn settle_mode(
    state: &mut State,
    to: AgentId,
    id: &str,
    decide: impl FnOnce(&[Owed]) -> DeliveryMode,
) -> DeliveryMode {
    let mode = decide(state.owed.get(&to).map_or(&[][..], Vec::as_slice));
    if mode != DeliveryMode::Queue {
        state.deliveries.insert(id.to_string(), mode);
    }
    mode
}

/// How the inbox message `prompt` reaches its agent if that is busy, as
/// settled when it was sent ([`settle_mode`]); forgotten once taken.
pub(super) fn take_mode(hub: &AgentHub, prompt: &str) -> DeliveryMode {
    let Some(id) = inbox::id_of(prompt) else {
        return DeliveryMode::Queue;
    };
    lock(&hub.inbox.state)
        .deliveries
        .remove(id)
        .unwrap_or(DeliveryMode::Queue)
}

/// Whether `agent` has a turn running, here or in the cloud.
fn is_busy(state: &LoopState<'_>, agent: AgentId) -> bool {
    state.hub.is_running(agent) || state.cloud.is_running(agent)
}

/// Give the inbox message `prompt`, shown in chats as `shown`, to `to`
/// as `mode` says, when `to` is busy and `mode` doesn't just queue it.
/// Returns whether it was given; when not, the caller queues it as any
/// message.
pub(super) async fn deliver_busy(
    state: &mut LoopState<'_>,
    to: AgentId,
    mode: DeliveryMode,
    prompt: &str,
    shown: &str,
) -> bool {
    if mode == DeliveryMode::Queue || !is_busy(state, to) {
        return false;
    }
    info!(agent = %to, %shown, mode = mode.as_str(), "Delivering a follow-up to a busy agent");
    match mode {
        DeliveryMode::Inject => inject(state, to, prompt, shown).await,
        DeliveryMode::Interrupt => {
            interrupt(state, to, prompt, shown).await;
            true
        }
        DeliveryMode::Queue => false,
    }
}

/// Send `prompt` into `to`'s running turn, saying so in its chat. Returns
/// whether it went; when the turn no longer takes input, the chat says
/// the message waits instead.
async fn inject(state: &mut LoopState<'_>, to: AgentId, prompt: &str, shown: &str) -> bool {
    let sent = steer(state, to, SteerSource::Inbox, prompt).await;
    if sent {
        super::saved::keep_until_turn_ends(&state.hub, to, prompt);
    }
    let how = if sent { INJECTED } else { INJECT_MISSED };
    chat_line(state, to, shown, how).await;
    sent
}

/// Put `prompt` at the front of `to`'s queue and stop its running turn,
/// so its next turn opens on it, saying so in its chat.
async fn interrupt(state: &mut LoopState<'_>, to: AgentId, prompt: &str, shown: &str) {
    super::saved::delivered(&state.hub, to, prompt);
    let work = Work::Prompt {
        prompt: Prompt {
            urgent: true,
            ..Prompt::inbox(format!("{INTERRUPT_LABEL}{prompt}"), Request::Resume)
        },
        shown: false,
    };
    state.queued.push_front(to, work);
    crate::event_loop::hud::send_queued(state, to).await;
    chat_line(state, to, shown, INTERRUPTED).await;
    stop_turn(state, to).await;
}

/// Show `shown`, a follow-up's line, in `to`'s chat with `how` it went.
async fn chat_line(state: &LoopState<'_>, to: AgentId, shown: &str, how: &str) {
    AgentUi::new(state.commands.clone(), to)
        .send(system_message(format!("{shown} · {how}")))
        .await;
}

/// `answered`, what one turn answers, without the follow-ups that another
/// answer to the same sender covers: a follow-up with no todo of its own
/// adds to the work it followed up, so that work's report answers it.
pub(super) fn covered<T>(answered: Vec<(Owed, T)>) -> Vec<(Owed, T)> {
    let folds = |owed: &Owed| owed.follow_up && owed.todo.is_none();
    let reported: HashSet<AgentId> = answered
        .iter()
        .filter(|(owed, _)| !folds(owed))
        .map(|(owed, _)| owed.from)
        .collect();
    answered
        .into_iter()
        .filter(|(owed, _)| !folds(owed) || !reported.contains(&owed.from))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const THREAD: &str = "inbox:footer";

    fn owed(from: AgentId, thread: &str) -> Owed {
        Owed {
            id: "a1".into(),
            kind: InboxKind::Assignment,
            from,
            thread: thread.into(),
            subject: "Footer".into(),
            todo: Some("3".into()),
            withdrawn: false,
            fresh: false,
            taken: true,
            follow_up: false,
            pushes: Some(Vec::new()),
            brief: String::new(),
        }
    }

    const LEAD: AgentId = AgentId::new([1; 32]);
    const OTHER_THREAD: &str = "inbox:other";

    /// How a message from `from` of `kind`, in `thread` for `todo`,
    /// reaches a member that owes the lead `owed`.
    fn mode(
        owed: &Owed,
        from: AgentId,
        kind: InboxKind,
        about: (&str, Option<&str>),
    ) -> DeliveryMode {
        default_mode(std::slice::from_ref(owed), from, kind, about, false)
    }

    #[test]
    fn the_default_injects_a_follow_up_on_work_under_way() {
        use InboxKind::{Assignment, Request};
        let started = owed(LEAD, THREAD);
        let inject = DeliveryMode::Inject;
        assert_eq!(mode(&started, LEAD, Request, (THREAD, None)), inject);
        assert_eq!(mode(&started, LEAD, Assignment, (THREAD, None)), inject);
        let same_todo = (OTHER_THREAD, Some("3"));
        assert_eq!(mode(&started, LEAD, Assignment, same_todo), inject);
    }

    #[test]
    fn the_default_queues_anything_else() {
        use InboxKind::{Assignment, Reply, Request};
        let started = owed(LEAD, THREAD);
        let queue = DeliveryMode::Queue;
        let other = AgentId::new([2; 32]);
        assert_eq!(mode(&started, LEAD, Request, (OTHER_THREAD, None)), queue);
        let other_todo = (OTHER_THREAD, Some("4"));
        assert_eq!(mode(&started, LEAD, Assignment, other_todo), queue);
        assert_eq!(mode(&started, other, Request, (THREAD, None)), queue);
        assert_eq!(mode(&started, LEAD, Reply, (THREAD, None)), queue);
        let untaken = Owed {
            taken: false,
            ..owed(LEAD, THREAD)
        };
        assert_eq!(mode(&untaken, LEAD, Request, (THREAD, None)), queue);
        let withdrawn = Owed {
            withdrawn: true,
            ..owed(LEAD, THREAD)
        };
        assert_eq!(mode(&withdrawn, LEAD, Request, (THREAD, None)), queue);
        let fresh = default_mode(&[started], LEAD, Assignment, (THREAD, Some("3")), true);
        assert_eq!(fresh, queue, "fresh work never goes into a turn");
        assert_eq!(
            default_mode(&[], LEAD, Request, (THREAD, None), false),
            queue
        );
    }

    #[test]
    fn a_follow_up_folds_into_the_report_on_the_work_it_followed_up() {
        let lead = AgentId::new([1; 32]);
        let peer = AgentId::new([2; 32]);
        let follow_up = |from| Owed {
            id: "f".into(),
            kind: InboxKind::Request,
            todo: None,
            taken: false,
            follow_up: true,
            ..owed(from, THREAD)
        };
        let answered = vec![
            (owed(lead, THREAD), 0),
            (follow_up(lead), 1),
            (follow_up(peer), 2),
        ];
        let kept: Vec<usize> = covered(answered).into_iter().map(|(_, at)| at).collect();
        assert_eq!(kept, [0, 2], "the lead's report covers its follow-up");

        let with_todo = Owed {
            todo: Some("4".into()),
            ..follow_up(lead)
        };
        let answered = vec![(owed(lead, THREAD), 0), (with_todo, 1)];
        assert_eq!(covered(answered).len(), 2, "its own todo needs its report");
    }
}
