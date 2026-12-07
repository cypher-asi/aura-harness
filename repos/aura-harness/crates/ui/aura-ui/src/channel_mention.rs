//! `#` channel mentions: how a channel picked in the composer is written
//! into the message it sends, and read back from it.
//!
//! # Format
//!
//! A picked channel goes out as a markdown link holding the channel's
//! stable id, with its name as the link's title:
//!
//! ```text
//! [#zode](aura-channel:c1 "Zode release")
//! ```
//!
//! The chat draws the label, `#zode`, as a link that opens the channel by
//! its id ([`channel_id`]); an agent reading the message gets the slug,
//! the id and the name from the token itself.
//!
//! # Invariants
//!
//! * Only words the user picked become tokens ([`link_picked`]). A `#`
//!   typed without a pick (`#123`, `# Heading`, a hand-typed `#zode`)
//!   stays plain text.
//! * The link goes by id, never by slug: a channel renamed later still
//!   opens, and a slug taken over by another channel never opens the
//!   wrong one. The label keeps the slug it had when sent, like a quote.
//! * The title is cleaned ([`clean_title`]) so it can neither end the
//!   link early nor read as an `@` mention of a member.

use std::borrow::Cow;

/// Where a channel mention's link goes, before the channel's id.
pub const SCHEME: &str = "aura-channel:";

/// A channel the user picked from the `#` picker for the draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelPick {
    /// Its slug as picked, written after the `#`
    pub slug: String,
    /// Its id, which the link holds
    pub id: String,
    /// What it is called, the link's title
    pub title: String,
}

/// The link that opens channel `id`.
#[must_use]
pub fn link_url(id: &str) -> String {
    format!("{SCHEME}{id}")
}

/// The channel id an `aura-channel:` link goes to, if `url` is one.
#[must_use]
pub fn channel_id(url: &str) -> Option<&str> {
    url.strip_prefix(SCHEME).filter(|id| is_link_id(id))
}

/// Whether `id` can stand in a link's target as it is: not empty, and no
/// blank, bracket, quote or backslash that would end or break it.
fn is_link_id(id: &str) -> bool {
    !id.is_empty()
        && !id
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "()[]<>\"\\".contains(c))
}

/// The token of channel `slug` (`id`, called `title`):
/// `[#slug](aura-channel:id "title")`, the title left out when nothing
/// of it is left once cleaned. `None` when the slug or the id could not
/// be written into a link.
#[must_use]
pub fn token(slug: &str, id: &str, title: &str) -> Option<String> {
    if !is_slug(slug) || !is_link_id(id) {
        return None;
    }
    let url = link_url(id);
    let title = clean_title(title);
    Some(if title.is_empty() {
        format!("[#{slug}]({url})")
    } else {
        format!("[#{slug}]({url} \"{title}\")")
    })
}

/// Whether `slug` reads as a channel's slug: `a-z`, `0-9` and `-`.
fn is_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// `title` with what could break the link (`"`, `\`, brackets and
/// parentheses) or read as a mention (`@`) left out, its blanks folded
/// into single spaces.
fn clean_title(title: &str) -> String {
    let kept: String = title
        .chars()
        .filter(|c| !"\"\\[]()@".contains(*c) && !c.is_control())
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` with each channel token in it put back as its label, `#slug`,
/// for a one-line preview that draws no markdown.
#[must_use]
pub fn plain(text: &str) -> Cow<'_, str> {
    if !text.contains(SCHEME) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("[#") {
        let Some((label, _, len)) = token_at(&rest[at..]) else {
            out.push_str(&rest[..at + 2]);
            rest = &rest[at + 2..];
            continue;
        };
        out.push_str(&rest[..at]);
        out.push_str(label);
        rest = &rest[at + len..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// Recognized channel links as (visible label, stable channel ID).
pub fn links(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.match_indices("[#")
        .filter_map(move |(at, _)| token_at(&text[at..]).map(|(label, id, _)| (label, id)))
}

fn token_at(text: &str) -> Option<(&str, &str, usize)> {
    let close = text.find(']')?;
    let label = &text[1..close];
    if !label.strip_prefix('#').is_some_and(is_slug) {
        return None;
    }
    let target = text[close + 1..].strip_prefix('(')?;
    if !target.starts_with(SCHEME) {
        return None;
    }
    let end = target.find(')')?;
    let url = target[..end].split_ascii_whitespace().next()?;
    Some((label, channel_id(url)?, close + 2 + end + 1))
}

/// Characters a mention may be followed by that are not part of it.
const TRAILING_PUNCTUATION: &[char] = &[',', '.', ':', ';', '!', '?', ')', '"', '\''];

/// `text` with each `#slug` word of `picks` made its channel's token. A
/// word counts where it starts the text or follows a blank, its trailing
/// punctuation kept after the token; every other `#` stays as typed.
#[must_use]
pub fn link_picked(text: &str, picks: &[ChannelPick]) -> String {
    if picks.is_empty() || !text.contains('#') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut start = 0;
    for (at, word) in words(text) {
        let Some(name) = word.strip_prefix('#') else {
            continue;
        };
        let slug = name.trim_end_matches(TRAILING_PUNCTUATION);
        let Some(token) = (picks.iter())
            .find(|pick| pick.slug == slug)
            .and_then(|pick| token(&pick.slug, &pick.id, &pick.title))
        else {
            continue;
        };
        out.push_str(&text[start..at]);
        out.push_str(&token);
        start = at + 1 + slug.len();
    }
    out.push_str(&text[start..]);
    out
}

/// The blank-separated words of `text`, each with the byte it starts at.
fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split(char::is_whitespace)
        .scan(0, |at, word| {
            let start = *at;
            // Every word but the last is followed by one blank character.
            *at += word.len()
                + text[start + word.len()..]
                    .chars()
                    .next()
                    .map_or(0, char::len_utf8);
            Some((start, word))
        })
        .filter(|(_, word)| !word.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zode() -> ChannelPick {
        ChannelPick {
            slug: "zode".to_string(),
            id: "c1".to_string(),
            title: "Zode release".to_string(),
        }
    }

    #[test]
    fn a_token_holds_the_slug_the_id_and_the_name() {
        assert_eq!(
            token("zode", "c1", "Zode release").as_deref(),
            Some("[#zode](aura-channel:c1 \"Zode release\")")
        );
        assert_eq!(
            token("zode", "c1", "  ").as_deref(),
            Some("[#zode](aura-channel:c1)")
        );
    }

    #[test]
    fn a_title_never_breaks_the_link_or_mentions_anyone() {
        assert_eq!(
            token("ops", "c2", "Ops \"night\" (x) [y] \\ @RUS1\n  team").as_deref(),
            Some("[#ops](aura-channel:c2 \"Ops night x y RUS1 team\")")
        );
    }

    #[test]
    fn no_token_for_a_slug_or_id_a_link_cannot_hold() {
        assert_eq!(token("Zode", "c1", ""), None);
        assert_eq!(token("", "c1", ""), None);
        assert_eq!(token("zode", "c 1", ""), None);
        assert_eq!(token("zode", "c)1", ""), None);
        assert_eq!(token("zode", "", ""), None);
    }

    #[test]
    fn the_channel_id_is_read_from_its_link_only() {
        assert_eq!(channel_id("aura-channel:c1"), Some("c1"));
        assert_eq!(channel_id(&link_url("4f1e-77")), Some("4f1e-77"));
        assert_eq!(channel_id("aura-channel:"), None);
        assert_eq!(channel_id("aura-agent:c1"), None);
        assert_eq!(channel_id("https://x.dev"), None);
    }

    #[test]
    fn plain_puts_each_token_back_as_its_label() {
        let sent = link_picked("ask in #zode, then #zode.", &[zode()]);
        assert_eq!(plain(&sent), "ask in #zode, then #zode.");
        let text = "a [#x](https://x.dev) and [#bad](aura-channel:c1 \"t\"";
        assert_eq!(plain(text), text, "not a whole token");
        assert!(matches!(plain("no tokens #zode"), Cow::Borrowed(_)));
    }

    #[test]
    fn only_picked_slugs_become_tokens() {
        let picks = [zode()];
        assert_eq!(
            link_picked("see #zode, and #zode!", &picks),
            "see [#zode](aura-channel:c1 \"Zode release\"), and \
             [#zode](aura-channel:c1 \"Zode release\")!"
        );
        for kept in [
            "#123 is the issue",
            "# Heading\n\n## Sub",
            "#ops is not picked",
            "a#zode b",
            "#zodeish",
            "#Zode",
        ] {
            assert_eq!(link_picked(kept, &picks), kept);
        }
    }

    #[test]
    fn link_picked_keeps_the_blanks_around_the_words() {
        assert_eq!(
            link_picked("#zode\n\tdone  é #zode", &[zode()]),
            "[#zode](aura-channel:c1 \"Zode release\")\n\tdone  é \
             [#zode](aura-channel:c1 \"Zode release\")"
        );
        assert_eq!(link_picked("hello", &[]), "hello");
    }
}
