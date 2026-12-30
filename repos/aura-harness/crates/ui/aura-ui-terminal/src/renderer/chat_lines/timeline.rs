//! Which messages a frame shows, in which blocks, and where each block
//! falls in its turn.

mod channel;
pub(super) use channel::ChannelView;

use super::TurnPlace;
use crate::components::{Message, MessageRole};
use crate::events::{
    merge_timeline, ChannelPostAuthor, ChannelPostView, MessageData, TimelineItem,
};
use std::hash::{Hash, Hasher};
use std::ops::Range;

/// Messages grouped into blocks: consecutive agent steps share one, and so
/// do consecutive notices. A plan card is a block of its own.
pub(super) fn block_runs(messages: &[&Message]) -> Vec<Range<usize>> {
    let mut runs: Vec<Range<usize>> = Vec::new();
    let is_activity =
        |i: usize| messages[i].activity_step().is_some() && super::plan_card(messages[i]).is_none();
    let is_notice = |i: usize| is_notice(messages[i]);
    for i in 0..messages.len() {
        match runs.last_mut() {
            Some(run)
                if (is_activity(i) && is_activity(run.end - 1))
                    || (is_notice(i) && is_notice(run.end - 1)) =>
            {
                run.end = i + 1;
            }
            _ => runs.push(i..i + 1),
        }
    }
    runs
}

/// A one-line system message such as `policy: read_file allowed by …`.
pub(super) fn is_notice(message: &Message) -> bool {
    message.role() == MessageRole::System
        && message.activity_step().is_none()
        && message.shell_run().is_none()
        && message.boot_console().is_none()
        && !message.content().trim().is_empty()
        && !message.content().contains('\n')
}

/// `history` without the notices it would show twice: a notice that
/// repeats the one right before it, and a notice whose line the harness
/// prompt after its run of notices shows again (see
/// [`Message::harness_notice`]). A chat saved before the harness stopped
/// posting both holds such pairs; each shows once.
pub(super) fn without_echoes<'m>(history: &[&'m Message]) -> Vec<&'m Message> {
    let mut kept: Vec<&Message> = Vec::with_capacity(history.len());
    for (at, message) in history.iter().enumerate() {
        if is_notice(message) {
            let repeats = kept
                .last()
                .is_some_and(|last| is_notice(last) && last.content() == message.content());
            if repeats || echoed_after(&history[at + 1..], message.content()) {
                continue;
            }
        }
        kept.push(*message);
    }
    kept
}

/// Whether the first message of `after` past its notices is a harness
/// prompt that shows `line` as one of its lines.
fn echoed_after(after: &[&Message], line: &str) -> bool {
    let Some(next) = after.iter().find(|message| !is_notice(message)) else {
        return false;
    };
    // Most notices are not echoed: a search of the prompt's text spares
    // reading it as a notice.
    let words = line.split_once(": ").map_or(line, |(_, words)| words);
    next.role() == MessageRole::User
        && next.content().contains(words)
        && next
            .harness_notice()
            .is_some_and(|lines| lines.iter().any(|shown| shown == line))
}

/// Each block's place in its turn. A prompt starts a turn; the agent's
/// last block in it carries the footer of the turn's latest reply, and
/// steps are numbered in order across the turn.
pub(super) fn turn_places<'a>(shown: &[&'a Message], runs: &[Range<usize>]) -> Vec<TurnPlace<'a>> {
    let mut places: Vec<TurnPlace<'a>> = Vec::with_capacity(runs.len());
    let mut last_agent: Option<usize> = None;
    let mut meta: Option<&'a Message> = None;
    let mut steps = 0;
    let mut started_ms = shown.first().map_or(0, |m| m.timestamp_ms());
    for run in runs {
        let first = shown[run.start];
        // A post neither starts the agent's turn nor ends it.
        if first.author().is_some() {
            places.push(TurnPlace {
                meta: None,
                first_step: steps + 1,
                started_ms,
                ended_ms: None,
            });
            continue;
        }
        if first.role() == MessageRole::User {
            close_turn(&mut places, last_agent.take(), meta.take());
            steps = 0;
            started_ms = first.timestamp_ms();
        }
        let agent = first.role() == MessageRole::Assistant;
        if agent {
            last_agent = Some(places.len());
        }
        places.push(TurnPlace {
            meta: None,
            first_step: steps + 1,
            started_ms,
            ended_ms: None,
        });
        steps += shown[run.clone()]
            .iter()
            .filter(|m| m.activity_step().is_some())
            .count();
        if agent && first.activity_step().is_none() && first.model().is_some() {
            meta = Some(first);
        }
    }
    close_turn(&mut places, last_agent, meta);
    end_turns(&mut places);
    places
}

/// Set where each of `places`' turns ends: when the next turn's prompt
/// was sent, none for the last turn.
fn end_turns(places: &mut [TurnPlace<'_>]) {
    let mut ended = None;
    let mut later: Option<u64> = None;
    for place in places.iter_mut().rev() {
        if later.is_some_and(|start| start != place.started_ms) {
            ended = later;
        }
        place.ended_ms = ended;
        later = Some(place.started_ms);
    }
}

/// Set on the id of a channel post's message, so it never meets the ids
/// of the conversation's messages, which count up from 0.
const POST_ID: u64 = 1 << 63;

/// The key of the chat block channel post `seq` is drawn as: a post is a
/// block of its own, keyed by its message's id.
#[must_use]
pub(crate) const fn post_block_key(seq: u64) -> u64 {
    POST_ID | seq
}

/// The message a channel post is drawn as: the user's as a prompt, an
/// agent's as a reply, each under its author's label. Its id comes from
/// the post's `seq` and its revision from what it shows, so the lines laid
/// out for it are reused until it changes.
fn post_message(post: &ChannelPostView, text: &str) -> Message {
    let (role, author) = match &post.author {
        ChannelPostAuthor::User => (MessageRole::User, "You"),
        ChannelPostAuthor::Agent { code, name, .. } => (
            MessageRole::Assistant,
            code.as_deref()
                .filter(|code| !code.is_empty())
                .unwrap_or(name),
        ),
    };
    let label = if post.reply_to.is_some() {
        format!("{author} ↩")
    } else {
        author.to_string()
    };
    labeled_post(post, role, label, text)
}

fn labeled_post(post: &ChannelPostView, role: MessageRole, label: String, text: &str) -> Message {
    let mut hasher = std::hash::DefaultHasher::new();
    (&label, text, post.at_ms).hash(&mut hasher);
    let at = i64::try_from(post.at_ms)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .unwrap_or_default();
    Message::post(
        (POST_ID | post.seq, hasher.finish()),
        role,
        label,
        (text, at),
    )
}

/// `history` with `post_messages`, the messages of `posts`, among it in
/// the order [`merge_timeline`] puts them.
pub(super) fn interleave_posts<'a>(
    history: Vec<&'a Message>,
    posts: &[ChannelPostView],
    post_messages: &'a mut [Message],
    expanded: bool,
) -> Vec<&'a Message> {
    if posts.is_empty() {
        return history;
    }
    // Only the times are merged on; each list keeps its order, so the
    // merged entries are taken from the front of their own list.
    let stamps: Vec<MessageData> = history
        .iter()
        .map(|message| MessageData {
            timestamp_ms: Some(message.timestamp_ms()),
            ..MessageData::new(message.role(), String::new())
        })
        .collect();
    let mut history = history.into_iter();
    let mut rendered = post_messages.iter_mut();
    let timeline = merge_timeline(&stamps, posts);
    let mut shown = Vec::with_capacity(timeline.len());
    for run in timeline.chunk_by(|a, b| !expanded && channel::same_burst(a, b)) {
        match run.first() {
            Some(TimelineItem::Post(first)) => {
                if let Some(message) = rendered.next() {
                    if run.len() > 1 {
                        *message = channel::burst(first, run);
                        rendered.nth(run.len() - 2);
                    }
                    shown.push(&*message);
                }
            }
            Some(TimelineItem::Message(_)) => shown.extend(history.next()),
            None => {}
        }
    }
    shown
}

/// Put the footer of a turn's latest reply, `meta`, under its last block
/// from the agent, at `last`.
fn close_turn<'a>(places: &mut [TurnPlace<'a>], last: Option<usize>, meta: Option<&'a Message>) {
    if let Some(place) = last.and_then(|at| places.get_mut(at)) {
        place.meta = meta;
    }
}
