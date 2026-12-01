//! What a channel coordinator's model sees of its chat.
//!
//! The chat and the record keep every message. The model does not: each
//! turn sends a working set, because a coordinator's old tool output,
//! member snapshots and channel digests are stale by the next turn and
//! the status it needs is rebuilt for that turn. The set is the last
//! [`KEEP_EXCHANGES`] exchanges, verbatim, and one `<earlier>` note of a
//! line per exchange before them.
//!
//! The note is rebuilt from the note already stored, plus a line only
//! when an exchange falls out of the last two. Until then its bytes stay
//! put, so the provider's prompt cache still covers it.

use super::chat::DIGEST_HEADER;
use super::is_coordinator;
use aura_exec_tools::todo::TodoItem;
use aura_model::{ContentBlock, Message, Role};
use std::fmt::Write as _;

/// Exchanges kept verbatim. An exchange is a user prompt and everything
/// up to the next one, tool results included.
const KEEP_EXCHANGES: usize = 2;

/// Most characters of the `<earlier>` note, envelope included. The newest
/// lines are kept.
const EARLIER_CHARS: usize = 4_000;

/// Most characters of one note line's sentence.
const LINE_CHARS: usize = 160;

/// The note's tags.
const EARLIER_OPEN: &str = "<earlier>\n";
const EARLIER_CLOSE: &str = "</earlier>";

/// Replace `messages` with the coordinator's working set when
/// `definition` is the channel coordinator. Any other agent's transcript
/// is left as it is. The chat and the record are not inputs: they keep
/// the full transcript on their own.
pub(crate) fn prepare_model_context(definition: Option<&str>, messages: &mut Vec<Message>) {
    if is_coordinator(definition) {
        slim(messages);
    }
}

/// The open todos, for the current turn's preamble. Closed items are
/// left out. `None` when nothing is open, so a finished list adds no
/// bytes. Stored copies are stripped on the next turn ([`slim`]).
pub(crate) fn open_todos_block(todos: &[TodoItem]) -> Option<String> {
    let mut lines = String::new();
    for todo in todos.iter().filter(|todo| todo.status.is_open()) {
        let _ = writeln!(
            lines,
            "- {} {}: {}",
            todo.status.checkbox(),
            todo.id,
            flat(&todo.content)
        );
    }
    (!lines.is_empty()).then(|| format!("<open_todos>\n{lines}</open_todos>"))
}

/// `parts` joined for a turn's preamble, skipping the empty ones.
/// `None` when every part is empty.
pub(crate) fn join_preamble(parts: [Option<String>; 3]) -> Option<String> {
    let joined = parts
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    (!joined.is_empty()).then_some(joined)
}

/// `messages` as the working set, in place.
fn slim(messages: &mut Vec<Message>) {
    let mut lines = take_note(messages);
    let mut exchanges = exchanges_of(std::mem::take(messages));
    if exchanges.len() > KEEP_EXCHANGES {
        let fold_at = exchanges.len() - KEEP_EXCHANGES;
        for exchange in exchanges.drain(..fold_at) {
            lines.push(line_of(&exchange));
        }
    }
    lines = cap_lines(lines);
    let mut out = Vec::new();
    if let Some(note) = render_note(&lines) {
        out.push(note);
    }
    for mut exchange in exchanges {
        for message in &mut exchange {
            strip_message(message);
        }
        out.extend(exchange);
    }
    *messages = out;
}

/// The `<earlier>` note at the front of `messages`, removed. Empty when
/// the transcript has not been slimmed before.
fn take_note(messages: &mut Vec<Message>) -> Vec<String> {
    if !messages.first().is_some_and(is_earlier_note) {
        return Vec::new();
    }
    let note = messages.remove(0);
    note.text_content()
        .lines()
        .filter(|line| line.starts_with("- "))
        .map(str::to_string)
        .collect()
}

fn is_earlier_note(message: &Message) -> bool {
    message.role == Role::User && message.text_content().starts_with(EARLIER_OPEN)
}

/// Prompt turns in `messages`. A user message of tool results stays in
/// the turn that asked for them.
fn exchanges_of(messages: Vec<Message>) -> Vec<Vec<Message>> {
    let mut exchanges = Vec::new();
    let mut current = Vec::new();
    for message in messages {
        if is_prompt(&message) && !current.is_empty() {
            exchanges.push(std::mem::take(&mut current));
        }
        current.push(message);
    }
    if !current.is_empty() {
        exchanges.push(current);
    }
    exchanges
}

/// A user message that starts a turn: text, and not a tool result.
fn is_prompt(message: &Message) -> bool {
    message.role == Role::User
        && message
            .content
            .iter()
            .any(|block| matches!(block, ContentBlock::Text { text } if !text.is_empty()))
        && !message
            .content
            .iter()
            .any(|block| matches!(block, ContentBlock::ToolResult { .. }))
}

/// One note line for `exchange`: who asked, and the first sentence of
/// the reply.
fn line_of(exchange: &[Message]) -> String {
    let asked = prompt_text(exchange);
    format!("- {}: {}", who(&asked), reply_of(exchange, &asked))
}

fn prompt_text(exchange: &[Message]) -> String {
    exchange
        .iter()
        .find(|message| is_prompt(message))
        .map(|message| strip_stored_preamble(&message.text_content()))
        .unwrap_or_default()
}

/// Who `asked` is from: an inbox sender's code, the harness, or the user.
fn who(asked: &str) -> String {
    let mut lines = asked.lines();
    let first = lines.next().unwrap_or("").trim();
    let second = lines.next().unwrap_or("");
    if second.contains("(inbox ") {
        let name = first.split(':').next().unwrap_or(first).trim();
        return name.strip_suffix(" replied").unwrap_or(name).to_string();
    }
    if first == "Harness notice:" {
        return "harness".to_string();
    }
    "user".to_string()
}

fn reply_of(exchange: &[Message], asked: &str) -> String {
    let reply = exchange
        .iter()
        .filter(|message| message.role == Role::Assistant)
        .map(Message::text_content)
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if reply.split_whitespace().next().is_some() {
        return first_sentence(&reply);
    }
    let body = if asked
        .lines()
        .nth(1)
        .is_some_and(|line| line.contains("(inbox "))
    {
        asked.lines().skip(2).collect::<Vec<_>>().join(" ")
    } else {
        asked.to_string()
    };
    first_sentence(&body)
}

fn first_sentence(text: &str) -> String {
    let flat = flat(text);
    if flat.is_empty() {
        return "no reply".to_string();
    }
    let end = flat.find(". ").map_or(flat.len(), |at| at + 1);
    let mut sentence: String = flat[..end].chars().take(LINE_CHARS).collect();
    if flat[..end].chars().count() > LINE_CHARS {
        sentence.push_str("...");
    }
    sentence
}

fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The newest of `lines` that fit in [`EARLIER_CHARS`].
fn cap_lines(lines: Vec<String>) -> Vec<String> {
    let wrap = EARLIER_OPEN.len() + EARLIER_CLOSE.len();
    let mut kept = Vec::new();
    let mut used = wrap;
    for line in lines.into_iter().rev() {
        let cost = line.len() + 1;
        if used.saturating_add(cost) > EARLIER_CHARS {
            break;
        }
        used += cost;
        kept.push(line);
    }
    kept.reverse();
    kept
}

fn render_note(lines: &[String]) -> Option<Message> {
    if lines.is_empty() {
        return None;
    }
    let mut text = String::from(EARLIER_OPEN);
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    text.push_str(EARLIER_CLOSE);
    Some(Message::user(text))
}

fn strip_message(message: &mut Message) {
    if message.role != Role::User {
        return;
    }
    for block in &mut message.content {
        if let ContentBlock::Text { text } = block {
            *text = strip_stored_preamble(text);
        }
    }
}

/// `text` without a stored member snapshot, open-todo list or channel
/// digest at its front. The turn about to start injects a fresh copy.
fn strip_stored_preamble(text: &str) -> String {
    let mut rest = text;
    loop {
        let next = strip_one_prefix(rest);
        if next.len() == rest.len() {
            break;
        }
        rest = next;
    }
    rest.trim_start_matches('\n').to_string()
}

fn strip_one_prefix(text: &str) -> &str {
    if let Some(rest) = strip_block(text, "<members_now>\n", "</members_now>") {
        return rest;
    }
    if let Some(rest) = strip_block(text, "<open_todos>\n", "</open_todos>") {
        return rest;
    }
    if let Some(rest) = strip_digest(text) {
        return rest;
    }
    text
}

fn strip_block<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let rest = text.strip_prefix(open)?;
    let end = rest.find(close)?;
    let after = &rest[end + close.len()..];
    Some(after.strip_prefix('\n').unwrap_or(after))
}

fn strip_digest(text: &str) -> Option<&str> {
    let rest = text.strip_prefix(DIGEST_HEADER)?;
    let rest = rest.strip_prefix('\n').unwrap_or(rest);
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line == "\n" {
            offset += line.len();
            break;
        }
        offset += line.len();
    }
    Some(&rest[offset..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_definitions::COORDINATOR_DEFINITION;
    use aura_exec_tools::todo::TodoStatus;
    use aura_model::ToolResultContent;

    fn preamble(body: &str) -> Message {
        Message::user(format!(
            "<members_now>\n- M1: free\n</members_now>\n<open_todos>\n- [ ] 1: Ship it\n</open_todos>\n{DIGEST_HEADER}\nuser: earlier post\n\n{body}"
        ))
    }

    fn call(id: &str, name: &str) -> Message {
        Message::new(
            Role::Assistant,
            vec![ContentBlock::tool_use(id, name, serde_json::json!({}))],
        )
    }

    fn result(id: &str, body: &str) -> Message {
        Message::tool_results(vec![(id.to_string(), ToolResultContent::text(body), false)])
    }

    fn exchange(user: Message, reply: &str) -> Vec<Message> {
        vec![user, Message::assistant(reply)]
    }

    /// Four turns: two to fold, then the two the model still sees whole.
    fn long_transcript() -> Vec<Message> {
        let mut messages = Vec::new();
        messages.extend(exchange(
            preamble("Fix the footer links."),
            "Footer links are fixed. The PR is up.",
        ));
        // The tool round sits inside the first exchange, ahead of its reply.
        let reply = messages.pop().unwrap();
        messages.push(call("t1", "list_agents"));
        messages.push(result("t1", &"x".repeat(8_000)));
        messages.push(reply);
        messages.push(preamble(
            "RUS209 replied: Footer\n(inbox reply abc from RUS209, Reviewer)\n\nDone.",
        ));
        messages.push(Message::assistant("Archived RUS209."));
        messages.extend(exchange(preamble("what is left?"), "The queue is clear."));
        let reply = messages.pop().unwrap();
        messages.push(call("t2", "queue_status"));
        messages.push(result("t2", "queue is empty"));
        messages.push(reply);
        messages.extend(exchange(preamble("ship it"), "Shipped."));
        messages
    }

    fn note(messages: &[Message]) -> String {
        messages
            .first()
            .filter(|message| is_earlier_note(message))
            .map(Message::text_content)
            .unwrap_or_default()
    }

    fn dumped(messages: &[Message]) -> String {
        serde_json::to_string(messages).unwrap()
    }

    #[test]
    fn a_long_transcript_keeps_the_last_two_exchanges_and_a_short_note() {
        let mut messages = long_transcript();
        prepare_model_context(Some(COORDINATOR_DEFINITION), &mut messages);

        let earlier = note(&messages);
        assert!(earlier.starts_with("<earlier>\n"), "{earlier}");
        assert!(
            earlier.contains("- user: Footer links are fixed.\n"),
            "{earlier}"
        );
        assert!(
            earlier.contains("- RUS209: Archived RUS209.\n"),
            "{earlier}"
        );
        assert!(earlier.ends_with("\n</earlier>"), "{earlier}");
        assert!(
            !earlier.contains("xxxxxxxx"),
            "folded tool output stays out"
        );

        let body = dumped(&messages);
        assert!(body.contains("queue is empty"), "{body}");
        assert!(body.contains("The queue is clear."), "{body}");
        assert!(body.contains("Shipped."), "{body}");
        assert!(
            !body.contains(&"x".repeat(100)),
            "the old tool result is gone"
        );
        assert!(!body.contains("<members_now>"), "{body}");
        assert!(!body.contains("<open_todos>"), "{body}");
        assert!(!body.contains(DIGEST_HEADER), "{body}");
        assert!(body.contains("what is left?"), "{body}");
        assert!(body.contains("ship it"), "{body}");
    }

    #[test]
    fn slimming_again_leaves_the_note_unchanged_until_an_exchange_falls_out() {
        let mut once = long_transcript();
        prepare_model_context(Some(COORDINATOR_DEFINITION), &mut once);
        let mut twice = once.clone();
        prepare_model_context(Some(COORDINATOR_DEFINITION), &mut twice);
        assert_eq!(dumped(&once), dumped(&twice));

        let mut grown = once.clone();
        grown.push(Message::user("one more"));
        grown.push(Message::assistant("Noted."));
        prepare_model_context(Some(COORDINATOR_DEFINITION), &mut grown);
        let old = note(&once);
        let prefix = old.trim_end_matches(EARLIER_CLOSE);
        assert!(note(&grown).starts_with(prefix), "{}", note(&grown));
        assert!(
            note(&grown).contains("- user: The queue is clear.\n"),
            "{}",
            note(&grown)
        );
    }

    #[test]
    fn a_non_coordinator_transcript_is_left_alone() {
        let original = long_transcript();
        let mut messages = original.clone();
        prepare_model_context(Some("engineer"), &mut messages);
        assert_eq!(dumped(&messages), dumped(&original));
        prepare_model_context(None, &mut messages);
        assert_eq!(dumped(&messages), dumped(&original));
    }

    #[test]
    fn the_note_stops_growing_once_it_is_full() {
        let sentence = "word ".repeat(24);
        let mut messages = Vec::new();
        for n in 0..40 {
            messages.extend(exchange(
                Message::user(format!("ask {n}")),
                &format!("{sentence}done {n}."),
            ));
        }
        prepare_model_context(Some(COORDINATOR_DEFINITION), &mut messages);
        let earlier = note(&messages);
        assert!(earlier.len() <= EARLIER_CHARS, "{}", earlier.len());
        assert!(earlier.contains("done 37."), "{earlier}");
        assert!(
            !earlier.contains("done 0."),
            "the oldest lines are the ones dropped"
        );
    }

    #[test]
    fn open_todos_are_the_ones_still_to_do() {
        let todos = vec![
            item("1", "Ship the footer", TodoStatus::InProgress),
            item("2", "Write the tests", TodoStatus::Pending),
            item("3", "Old work", TodoStatus::Completed),
        ];
        let block = open_todos_block(&todos).unwrap();
        assert!(block.starts_with("<open_todos>\n"), "{block}");
        assert!(block.contains("[~] 1: Ship the footer"), "{block}");
        assert!(block.contains("[ ] 2: Write the tests"), "{block}");
        assert!(!block.contains("Old work"), "{block}");
        assert!(open_todos_block(&todos[2..]).is_none());
    }

    fn item(id: &str, content: &str, status: TodoStatus) -> TodoItem {
        TodoItem {
            id: id.to_string(),
            content: content.to_string(),
            status,
            assignee: None,
            proof: None,
        }
    }
}
