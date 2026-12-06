//! A reply the user sent, as the chat shows it: the quote the agent reads
//! (`aura_ui::reply`) folded to one line over the user's words, so the
//! chat stays about what they wrote.
//!
//! ```text
//! > ↩ **RUS561** · The merge queue is green; shipping the fix now.
//!
//! Thanks, looks good.
//! ```
//!
//! The line is markdown read the way the rest of the message is, so the
//! grid and the front end that draws the chat itself show the same
//! quote: a bar (`Element::Quote` in the doc), the author in bold and
//! the quote's first words, cut to [`MOST_CHARS`] with `…`. What the
//! author and the words hold that markdown reads is escaped. Only the
//! user's messages and posts are folded; an agent quoting the head in
//! its own text is shown as written.

use crate::components::MessageRole;
use std::borrow::Cow;

/// Most characters of the quote's words the line shows.
const MOST_CHARS: usize = 60;

/// `content`, of a message of `role`, as the chat shows it: a reply the
/// user sent with its quote on one line, anything else as it is.
pub(super) fn shown(content: &str, role: MessageRole) -> Cow<'_, str> {
    if role != MessageRole::User {
        return Cow::Borrowed(content);
    }
    let Some(replied) = aura_ui::reply::split(content) else {
        return Cow::Borrowed(content);
    };
    let author = escaped(replied.author);
    let words = escaped(&cut(replied.excerpt()));
    let line = if words.is_empty() {
        format!("> ↩ **{author}**")
    } else {
        format!("> ↩ **{author}** · {words}")
    };
    Cow::Owned(format!("{line}\n\n{}", replied.body))
}

/// `text` cut to [`MOST_CHARS`] characters, with `…` when it was longer.
fn cut(text: &str) -> String {
    match text.char_indices().nth(MOST_CHARS) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text.to_string(),
    }
}

/// `text` with a `\` before each character markdown's inline reading
/// takes for markup.
fn escaped(text: &str) -> String {
    const MARKUP: &[char] = &['\\', '`', '*', '_', '~', '[', ']', '!', '<', '>', '|'];
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if MARKUP.contains(&c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_ui::reply::ReplyTo;

    #[test]
    fn a_reply_shows_its_quote_on_one_line_over_the_words() {
        let sent = ReplyTo::new("RUS561", Some("t".into()), "Green.\nSecond line").wrap("Thanks");
        assert_eq!(
            shown(&sent, MessageRole::User),
            "> ↩ **RUS561** · Green.\n\nThanks"
        );
    }

    #[test]
    fn markup_in_the_quote_is_escaped_and_a_long_one_cut() {
        let long = format!("*bold* [x] {}", "y".repeat(200));
        let sent = ReplyTo::new("a_b", None, &long).wrap("ok");
        let shown = shown(&sent, MessageRole::User);
        let line = shown.lines().next().unwrap_or_default();
        assert!(
            line.starts_with("> ↩ **a\\_b** · \\*bold\\* \\[x\\] y"),
            "{line}"
        );
        assert!(line.ends_with('…'), "{line}");
    }

    #[test]
    fn other_text_and_other_roles_are_shown_as_written() {
        let sent = ReplyTo::new("You", None, "hi").wrap("yo");
        assert_eq!(shown(&sent, MessageRole::Assistant), sent.as_str());
        assert_eq!(shown("plain", MessageRole::User), "plain");
    }
}
