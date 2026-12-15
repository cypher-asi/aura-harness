//! Web and local file addresses written out in prose, without markdown around them.

use super::inline::Linked;
use crate::app::chat_links::{is_url_char, strip_prefix_ignore_case};
use crate::app::is_openable_url;
use ratatui::{style::Style, text::Span};
use std::sync::Arc;

/// Characters that end a sentence or a quote rather than a URL, when a
/// URL ends with them.
const TRAILING: [char; 13] = [
    '.', ',', ';', ':', '!', '?', '\'', '"', '*', '_', '~', '\u{2019}', '\u{201d}',
];

/// The `file://`, `http://` or `https://` URL starting at `i` in `text`, and the
/// index just past it. It starts a word, so `xhttp://` is not one, and
/// runs to the next space or character a URL escapes, less what ends the
/// sentence after it: `.`, `,`, `;`, `:`, `!`, `?`, quotes, and a `)` or
/// `]` the URL did not open, as in `(see https://x.dev)`.
pub(super) fn bare_url(text: &str, i: usize) -> Option<(&str, usize)> {
    let starts_word = text[..i]
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_alphanumeric() && !matches!(c, '/' | '.' | '@' | '-'));
    if !starts_word {
        return None;
    }
    let rest = &text[i..];
    let file = strip_prefix_ignore_case(rest, "file://");
    let after = file
        .or_else(|| strip_prefix_ignore_case(rest, "https://"))
        .or_else(|| strip_prefix_ignore_case(rest, "http://"))?;
    let scheme = rest.len() - after.len();
    let len = rest.find(|c: char| !is_url_char(c)).unwrap_or(rest.len());
    let url = trim_trailing(&rest[..len]);
    (url.len() > scheme && (file.is_some() || !url[scheme..].starts_with(['/', '.'])))
        .then(|| (url, i + url.len()))
}

/// Web addresses go to the opener. File URIs become ordinary workspace
/// links, so the checkout and symlink checks still run at click time.
pub(super) fn address_target(url: &str) -> Option<Arc<str>> {
    if is_openable_url(url) {
        return Some(Arc::from(url));
    }
    let rest = strip_prefix_ignore_case(url, "file://")?;
    let path = strip_prefix_ignore_case(rest, "localhost").unwrap_or(rest);
    if !path.starts_with('/') || path.contains(['?', '#']) {
        return None;
    }
    let decoded = decode_path(path)?;
    if decoded.starts_with("//")
        || decoded.len() == 1
        || decoded.contains('\\')
        || decoded.contains(char::is_control)
        || decoded.split('/').any(|part| part == "..")
    {
        return None;
    }
    // Windows drive paths are written as file:///C:/... .
    let path = if cfg!(windows) && decoded.as_bytes().get(2..4) == Some(b":/") {
        decoded.strip_prefix('/')?
    } else {
        &decoded
    };
    // A filename cannot introduce Aura's line number or checkout metadata.
    let target = crate::app::file_links::file_link_url(path, None);
    (crate::app::file_links::file_link_target(&target)?.path == path).then_some(target)
}

/// Decode once, rejecting malformed escapes rather than opening a different file.
fn decode_path(path: &str) -> Option<String> {
    let mut bytes = path.bytes();
    let mut decoded = Vec::with_capacity(path.len());
    while let Some(byte) = bytes.next() {
        decoded.push(if byte == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            u8::try_from(high * 16 + low).ok()?
        } else {
            byte
        });
    }
    String::from_utf8(decoded).ok()
}

/// `text`, one line of plain text, in `style` with each web address in it
/// a link in `link_style`: no markdown is read, so a notice's `*` or `_`
/// stays as it is.
pub(super) fn linked_plain(text: &str, style: Style, link_style: Style) -> Linked {
    let mut linked = Linked::plain(Vec::new());
    let (mut plain_from, mut i) = (0, 0);
    while i < text.len() {
        let found = text[i..]
            .starts_with(['h', 'H', 'f', 'F'])
            .then(|| bare_url(text, i))
            .flatten()
            .and_then(|(url, end)| Some((url, end, address_target(url)?)));
        let Some((url, end, target)) = found else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        };
        if plain_from < i {
            linked
                .spans
                .push(Span::styled(text[plain_from..i].to_string(), style));
            linked.links.push(None);
        }
        linked.spans.push(Span::styled(url.to_string(), link_style));
        linked.links.push(Some(linked.urls.len()));
        linked.urls.push(target);
        (plain_from, i) = (end, end);
    }
    if plain_from < text.len() {
        linked
            .spans
            .push(Span::styled(text[plain_from..].to_string(), style));
        linked.links.push(None);
    }
    linked
}

/// `url` without the punctuation of the sentence it ends.
fn trim_trailing(mut url: &str) -> &str {
    loop {
        let Some(last) = url.chars().next_back() else {
            return url;
        };
        let unbalanced = |open: char| url.matches(open).count() < url.matches(last).count();
        let trims = TRAILING.contains(&last)
            || (last == ')' && unbalanced('('))
            || (last == ']' && unbalanced('['));
        if !trims {
            return url;
        }
        url = &url[..url.len() - last.len_utf8()];
    }
}

#[cfg(test)]
mod tests {
    use super::bare_url;

    fn found(text: &str) -> Option<&str> {
        let i = text.find(['h', 'H'])?;
        bare_url(text, i).map(|(url, _)| url)
    }

    #[test]
    fn a_url_ends_before_the_sentence_around_it() {
        for (text, url) in [
            ("see https://x.dev.", "https://x.dev"),
            ("https://x.dev, then", "https://x.dev"),
            ("is it https://x.dev/a?", "https://x.dev/a"),
            ("go: https://x.dev/a?b=1;", "https://x.dev/a?b=1"),
            ("'https://x.dev/'", "https://x.dev/"),
            ("(see https://x.dev/a)", "https://x.dev/a"),
            (
                "https://en.wikipedia.org/wiki/Rust_(language))",
                "https://en.wikipedia.org/wiki/Rust_(language)",
            ),
            ("[https://x.dev]", "https://x.dev"),
            ("HTTP://X.DEV!", "HTTP://X.DEV"),
            ("“https://x.dev”", "https://x.dev"),
            ("at http://localhost:8080/", "http://localhost:8080/"),
        ] {
            assert_eq!(found(text), Some(url), "{text}");
        }
    }

    #[test]
    fn what_only_looks_like_a_url_is_not_one() {
        for text in [
            "xhttps://x.dev",
            "https://",
            "https://.",
            "http:/x.dev",
            "hello",
            "https:///x",
        ] {
            assert_eq!(found(text), None, "{text}");
        }
    }

    #[test]
    fn the_end_is_just_past_the_url() {
        let text = "a https://x.dev. b";
        assert_eq!(bare_url(text, 2), Some(("https://x.dev", 15)));
    }
}
