//! Messages from agents and the harness, folded into one turn.
//!
//! Each turn reads the agent's working set again, so a burst of replies
//! and notices (members finishing about the same time, the merge queue
//! ending a batch) would cost a turn each, and a busy member would drain
//! its backlog one message a turn. Instead what waits in an agent's queue
//! when a turn starts goes in as one message ([`take_next`]): the first
//! queued work, with the messages right behind it, up to
//! [`FOLD_MESSAGES`] or [`FOLD_CHARS`]. A member's fold opens with a line
//! saying how many messages it holds and, when several senders asked
//! something, how to answer each, so each gets its own part
//! ([`super::inbox`]). A message for an idle coordinator also waits for
//! [`GATHER`], for others to fold with.
//!
//! # Invariants
//!
//! * Only messages that carry on the agent's work wait and fold: from
//!   other agents' inboxes, and from the harness. The user's messages,
//!   commands, builds, new assignments and the factory's own prompts
//!   start alone, and a fold stops at one.
//! * The queue's order holds: a fold takes from its front, where urgent
//!   messages wait ([`super::queue`]).
//! * What waits sits in the agent's queue, where its chat shows it and
//!   the inbox saves it.
//! * Queued work starts only on an idle agent: a window that ends while
//!   the agent runs leaves its queue to the end of that turn.
//! * A window of zero (most tests) holds nothing.

use super::queue::Queued;
use super::steering::SteerSource;
use super::subagents::lock;
use super::turns::{Prompt, Request, Work};
use super::LoopState;
use aura_core_types::AgentId;
use aura_ui::inbox::{self, InboxKind};
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tracing::info;

/// How long a message for an idle coordinator waits for others.
pub(crate) const GATHER: Duration = Duration::from_secs(20);

/// At most this many messages fold into one turn.
const FOLD_MESSAGES: usize = 20;

/// A fold takes no more messages once its text would pass this many
/// bytes, so a backlog doesn't fill the context in one turn: the rest
/// waits for the next.
const FOLD_CHARS: usize = 24_000;

/// The coordinators' open windows.
#[derive(Debug, Default)]
pub(crate) struct Gathering {
    window: Mutex<Duration>,
    /// When each open window ends
    ends: Mutex<HashMap<AgentId, Instant>>,
    wake: Notify,
}

impl Gathering {
    /// Windows of `window`.
    pub(crate) fn every(window: Duration) -> Self {
        Self {
            window: Mutex::new(window),
            ..Self::default()
        }
    }

    /// Windows of `window` from now on.
    #[cfg(test)]
    pub(crate) fn set_window(&self, window: Duration) {
        *lock(&self.window) = window;
    }

    /// Whether a message for `agent` waits: it does while a window is
    /// open, and the first opens one. Without a window it never does.
    fn hold(&self, agent: AgentId) -> bool {
        let window = *lock(&self.window);
        if window.is_zero() {
            return false;
        }
        let mut ends = lock(&self.ends);
        if let Entry::Vacant(end) = ends.entry(agent) {
            end.insert(Instant::now() + window);
            self.wake.notify_one();
        }
        true
    }

    /// Resolves once a window is over. The loop then calls
    /// [`Self::take_due`].
    pub(crate) async fn due(&self) {
        loop {
            let first_end = lock(&self.ends).values().min().copied();
            let Some(end) = first_end else {
                self.wake.notified().await;
                continue;
            };
            tokio::select! {
                () = tokio::time::sleep_until(end.into()) => return,
                () = self.wake.notified() => {}
            }
        }
    }

    /// The agents whose windows are over, those windows closed.
    pub(crate) fn take_due(&self) -> Vec<AgentId> {
        let now = Instant::now();
        let mut ends = lock(&self.ends);
        let due: Vec<AgentId> = ends
            .iter()
            .filter(|(_, end)| **end <= now)
            .map(|(agent, _)| *agent)
            .collect();
        for agent in &due {
            ends.remove(agent);
        }
        due
    }
}

/// Whether `work` for `agent` waits in its queue for more: `agent` is a
/// coordinator or a lead with no turn running, and `work` a message that carries
/// on its work.
pub(super) fn holds(state: &LoopState<'_>, agent: AgentId, work: &Work) -> bool {
    merged_text(work).is_some()
        && !state.hub.is_running(agent)
        && !state.cloud.is_running(agent)
        && super::channels::runs_members_agent(&state.hub, agent)
        && state.hub.loop_work.gather.hold(agent)
}

/// A window is over: start what waits for each of its coordinators that
/// has no turn running.
pub(super) async fn start_due(state: &mut LoopState<'_>) {
    for agent in state.hub.loop_work.gather.take_due() {
        if !state.hub.is_running(agent) {
            super::delivery::start_next(state, agent).await;
        }
    }
}

/// Take the work `agent` starts next from its queue: the first, with the
/// messages right behind it folded into it while they are messages and
/// fit ([`FOLD_MESSAGES`], [`FOLD_CHARS`]). A member's fold opens with
/// [`member_header`]; a coordinator's is the messages alone.
pub(super) fn take_next(state: &mut LoopState<'_>, agent: AgentId) -> Option<Work> {
    let first = state.queued.take_front(agent)?;
    let Some(text) = merged_text(&first.work) else {
        return Some(first.work);
    };
    let mut fold = Fold::of(text, &first);
    while fold.texts.len() < FOLD_MESSAGES {
        let Some(next) = state.queued.front(agent).and_then(merged_text) else {
            break;
        };
        if fold.chars + next.len() > FOLD_CHARS {
            break;
        }
        let Some(queued) = state.queued.take_front(agent) else {
            break;
        };
        fold.add(next, &queued);
    }
    let messages = fold.texts.len();
    let waited_ms = fold.oldest.elapsed().as_millis();
    if messages == 1 {
        info!(%agent, waited_ms, "A queued message starts");
        return Some(first.work);
    }
    let chars = fold.chars;
    info!(%agent, messages, chars, waited_ms, "Folded queued messages into one turn");
    let mut text = fold.texts.join("\n\n");
    if !super::channels::runs_members_agent(&state.hub, agent) {
        text = format!("{}\n\n{text}", member_header(&fold.texts));
    }
    Some(Work::Prompt {
        prompt: digest_prompt(text, fold.urgent),
        shown: false,
    })
}

/// The prompt of the digest `text`: the harness's own message, labelled
/// as one (once), so neither the model nor a chat takes it for the
/// user's; each message in it keeps its sender's header.
fn digest_prompt(text: String, urgent: bool) -> Prompt {
    let label = SteerSource::Harness.prefix();
    let text = if text.starts_with(label) {
        text
    } else {
        format!("{label}{text}")
    };
    Prompt {
        urgent,
        ..Prompt::notice(text)
    }
}

/// The messages a turn folds, as they are taken from the queue.
struct Fold {
    texts: Vec<String>,
    /// Their text's length in bytes
    chars: usize,
    /// When the one queued first was queued
    oldest: Instant,
    /// Whether any is urgent
    urgent: bool,
}

impl Fold {
    fn of(text: String, queued: &Queued) -> Self {
        Self {
            chars: text.len(),
            texts: vec![text],
            oldest: queued.queued_at,
            urgent: queued.urgent,
        }
    }

    fn add(&mut self, text: String, queued: &Queued) {
        self.chars += text.len();
        self.texts.push(text);
        self.oldest = self.oldest.min(queued.queued_at);
        self.urgent |= queued.urgent;
    }
}

/// What opens a member's turn of the folded messages `texts`: how many
/// there are, and when more than one sender asked something, that each
/// gets its own answer, which the inbox sends it alone
/// ([`super::inbox::answers`]).
fn member_header(texts: &[String]) -> String {
    let mut header = format!(
        "{} messages arrived while you worked. Handle each one, then carry on with your task.",
        texts.len()
    );
    let askers = askers(texts);
    if let [first, _, ..] = askers.as_slice() {
        header.push_str(&format!(
            " {} each asked you something: end your turn with an answer for each, each \
             starting on its own line with its sender's code (`{first}: …`). Each sender \
             gets only its own part.",
            and_list(&askers)
        ));
    }
    header
}

/// The codes of the senders of the requests among `texts`, each once, in
/// the order they asked.
fn askers(texts: &[String]) -> Vec<&str> {
    let mut codes = Vec::new();
    for text in texts {
        let asks = inbox::fold(text).is_some_and(|folded| folded.kind == InboxKind::Request);
        let code = inbox::sender(text).map(|from| from.split_once(", ").map_or(from, |(c, _)| c));
        match code {
            Some(code) if asks && !codes.contains(&code) => codes.push(code),
            _ => {}
        }
    }
    codes
}

/// `items` as a sentence lists them: `A`, `A and B`, `A, B and C`.
fn and_list(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The text of `work` when it may wait and fold: a message, from another
/// agent's inbox or the harness, that carries on the agent's work with
/// nothing but its text.
fn merged_text(work: &Work) -> Option<String> {
    let Work::Prompt { prompt, .. } = work else {
        return None;
    };
    let message = prompt.text.starts_with(SteerSource::Harness.prefix())
        || inbox::fold(&prompt.text).is_some();
    let carries_on = message
        && !prompt.mentions
        && prompt.attachments.is_empty()
        && prompt.request == Request::Resume
        && prompt.preamble.is_none();
    carries_on.then(|| prompt.text.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(code: &str, subject: &str) -> String {
        let header = inbox::header(InboxKind::Request, "1", code, "x", subject);
        format!("{header}\n\nWhat about {subject}?")
    }

    #[test]
    fn a_members_fold_names_the_senders_that_asked_something() {
        let reply = format!(
            "{}\n\nDone.",
            inbox::header(InboxKind::Reply, "2", "RUS3", "y", "Footer")
        );
        let texts = vec![
            "Harness notice:\nYour merge failed.".to_string(),
            request("RUS2", "the header"),
            reply,
            request("COO1", "the tests"),
            request("RUS2", "the footer"),
        ];
        let header = member_header(&texts);
        assert!(
            header.starts_with("5 messages arrived while you worked."),
            "{header}"
        );
        assert!(
            header.contains("RUS2 and COO1 each asked you something"),
            "{header}"
        );
        assert!(header.contains("(`RUS2: …`)"), "{header}");
        assert!(!header.contains("RUS3"), "a reply asks nothing: {header}");
    }

    #[test]
    fn one_sender_asking_needs_no_split() {
        let texts = vec![request("RUS2", "a"), request("RUS2", "b")];
        let header = member_header(&texts);
        assert!(!header.contains("asked you something"), "{header}");
    }

    #[test]
    fn only_messages_fold() {
        let prompt = |text: &str| Work::Prompt {
            prompt: Prompt::inbox(text.to_string(), Request::Resume),
            shown: false,
        };
        assert!(merged_text(&prompt("Harness notice:\nMerged.")).is_some());
        assert!(merged_text(&prompt(&request("RUS2", "a"))).is_some());
        assert!(
            merged_text(&prompt("Your plan is built. Ship it now.")).is_none(),
            "the factory's own prompts start alone"
        );
        let new = Work::Prompt {
            prompt: Prompt::inbox(request("COO1", "a"), Request::New),
            shown: false,
        };
        assert!(merged_text(&new).is_none(), "an assignment starts alone");
    }

    #[test]
    fn a_digest_is_the_harnesss_labelled_once_and_never_the_users() {
        use aura_core_types::PromptOrigin;
        let texts = vec![request("COO7", "PQ"), request("COO2", "Footer")];
        let member = format!("{}\n\n{}", member_header(&texts), texts.join("\n\n"));
        let prompt = digest_prompt(member, true);
        assert!(
            prompt
                .text
                .starts_with("Harness notice:\n2 messages arrived while you worked."),
            "{}",
            prompt.text
        );
        assert_eq!(prompt.origin, PromptOrigin::Harness);
        assert!(prompt.urgent);
        assert!(!prompt.mentions, "a digest attaches no files");

        let labelled = format!("Harness notice:\nMerged.\n\n{}", texts[0]);
        let prompt = digest_prompt(labelled.clone(), false);
        assert_eq!(prompt.text, labelled, "no doubled label");
        let coordinator = digest_prompt(texts.join("\n\n"), false);
        assert!(coordinator.text.starts_with("Harness notice:\nCOO7: PQ"));
        assert_eq!(coordinator.origin, PromptOrigin::Harness);
    }

    #[test]
    fn lists_read_as_sentences() {
        assert_eq!(and_list(&["A"]), "A");
        assert_eq!(and_list(&["A", "B"]), "A and B");
        assert_eq!(and_list(&["A", "B", "C"]), "A, B and C");
    }
}
