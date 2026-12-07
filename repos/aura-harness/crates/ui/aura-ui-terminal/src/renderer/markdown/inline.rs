//! Inline markdown: emphasis, strikethrough, code spans, links, escapes.
//!
//! Delimiters that never close render literally, so half-streamed replies
//! (`**still typ`) show their raw text until the closer arrives.
//!
//! Links are drawn in the link color, and the ones a click may open (see
//! [`is_openable_url`]) are kept with their URL, so the chat can find
//! them under the pointer. A web address written out in prose is a link
//! too, without the sentence's punctuation after it (see [`bare_url`]).
//!
//! Identifiers in the literal text (paths, branch names, commit hashes,
//! queue ids, PR numbers; see [`identifier_ranges`]) are terminal text,
//! as inline code is, outside links and table cells. They are styled
//! here, before the text wraps, as their face changes their width. One
//! that names a file, or inline code that is all a file's path, is a
//! link to it (`aura-file:`; see `app::file_links`), in prose only; one
//! that names a GitHub repo links to it (see `repo_refs`). A `#` channel
//! mention (`aura_ui::channel_mention`) shows its `#slug` label alone,
//! as a link to its channel.

mod delimiters;

use delimiters::{code_span, emphasis, escaped_char, run_length};
use super::identifiers::{file_path, identifier_ranges};
use super::repo_refs::repo_link;
use super::urls::bare_url;
use crate::app::file_links::{file_link_target, file_link_url, repo_link_target};
use crate::app::is_openable_url;
use crate::design::{is_terminal_text, terminal_text};
use crate::Theme;
use aura_ui::channel_mention;
use ratatui::{
    style::{Modifier, Style},
    text::Span,
};
use std::{ops::Range, sync::Arc};

/// Inline markdown parsed into spans, with the links among them.
#[derive(Debug, Default)]
pub(crate) struct Linked {
    pub(crate) spans: Vec<Span<'static>>,
    /// For each span, which of `urls` it links to, if any
    pub(crate) links: Vec<Option<usize>>,
    /// Where each link goes
    pub(crate) urls: Vec<Arc<str>>,
}

impl Linked {
    /// Put `more` after these spans, its links numbered after these.
    pub(crate) fn append(&mut self, more: Self) {
        let offset = self.urls.len();
        self.spans.extend(more.spans);
        self.links
            .extend(more.links.into_iter().map(|link| link.map(|i| i + offset)));
        self.urls.extend(more.urls);
    }

    /// Spans that link nowhere.
    pub(crate) fn plain(spans: Vec<Span<'static>>) -> Self {
        Self {
            links: vec![None; spans.len()],
            spans,
            urls: Vec::new(),
        }
    }
}

/// Parse inline markdown in `text` into styled spans layered on `base`.
#[cfg(test)]
pub(crate) fn parse_inline(text: &str, base: Style, theme: &Theme) -> Vec<Span<'static>> {
    parse_linked(text, base, theme).spans
}

/// [`parse_inline`], keeping which spans are links a click may open.
pub(crate) fn parse_linked(text: &str, base: Style, theme: &Theme) -> Linked {
    parse_with(text, base, (theme, true))
}

/// A table cell's inline markdown: as [`parse_inline`], but identifiers
/// in it stay as written, as the cells are on the grid already.
pub(crate) fn parse_cell(text: &str, base: Style, theme: &Theme) -> Vec<Span<'static>> {
    parse_with(text, base, (theme, false)).spans
}

/// Parse `text`, with identifiers made terminal text when `identifiers`.
fn parse_with(text: &str, base: Style, (theme, identifiers): (&Theme, bool)) -> Linked {
    let mut parser = Inline::new(theme, identifiers);
    parser.parse(text, base);
    let (spans, links) = parser
        .pieces
        .into_iter()
        .map(|(text, style, link)| (Span::styled(text, style), link))
        .unzip();
    Linked {
        spans,
        links,
        urls: parser.urls,
    }
}

/// Inline code is terminal text, as identifiers are, on the code box's
/// gray (`design::inline_code`); identifiers keep no shade.
fn code_style(base: Style, theme: &Theme) -> Style {
    crate::design::inline_code(theme, base)
}

/// Emphasis is italic only. Bold is not used, so a strong span keeps the
/// weight of the text around it.
fn emphasis_style(base: Style, modifier: Modifier, _theme: &Theme) -> Style {
    base.add_modifier(modifier.difference(Modifier::BOLD))
}

/// Links are gray (`muted`), like the other clickable text, and not
/// underlined: the chat underlines the one the pointer is on, so the
/// underline says a click opens it. A label's ` (url)` is part of the
/// same link and shares its gray.
fn link_style(base: Style, theme: &Theme) -> Style {
    base.fg(theme.colors.muted)
}

struct Inline<'t> {
    pieces: Vec<(String, Style, Option<usize>)>,
    urls: Vec<Arc<str>>,
    /// The link what is pushed now is part of
    link: Option<usize>,
    /// Whether identifiers in literal text are made terminal text
    identifiers: bool,
    theme: &'t Theme,
    /// In source mode, collect linked slices instead of rendered pieces.
    source: Option<&'t str>,
    /// Only match agents in ordinary prose, outside markdown links.
    codes: Option<&'t crate::app::AgentCodes>,
    ranges: Vec<Range<usize>>,
}

/// Byte ranges of clickable source text, including known agents in prose
/// but excluding markdown delimiters and fenced code.
pub(crate) fn source_link_ranges(
    text: &str,
    theme: &Theme,
    codes: &crate::app::AgentCodes,
) -> Vec<Range<usize>> {
    let mut parser = Inline::new(theme, true);
    parser.source = Some(text);
    parser.codes = (!codes.is_empty()).then_some(codes);
    let mut fenced = false;
    for line in text.lines() {
        if super::is_code_fence(line) {
            fenced = !fenced;
        } else if !fenced {
            parser.parse(line, Style::default());
        }
    }
    parser.ranges
}

/// Only nonempty slices contained in the input have a source range.
fn source_range(source: &str, text: &str) -> Option<Range<usize>> {
    if text.is_empty() {
        return None;
    }
    let start = (text.as_ptr() as usize).checked_sub(source.as_ptr() as usize)?;
    let end = start.checked_add(text.len())?;
    (end <= source.len()).then_some(start..end)
}

impl<'t> Inline<'t> {
    fn new(theme: &'t Theme, identifiers: bool) -> Self {
        Self {
            pieces: Vec::new(),
            urls: Vec::new(),
            link: None,
            identifiers,
            theme,
            source: None,
            codes: None,
            ranges: Vec::new(),
        }
    }

    /// `text` is a slice of the input, never a generated display string.
    fn push(&mut self, text: &str, style: Style) {
        if let Some(source) = self.source {
            if self.link.is_some() {
                self.ranges.extend(source_range(source, text));
            }
        } else {
            self.push_display(text, style);
        }
    }

    fn push_display(&mut self, text: &str, style: Style) {
        if text.is_empty() {
            return;
        }
        let link = self.link;
        match self.pieces.last_mut() {
            Some((last, last_style, last_link)) if *last_style == style && *last_link == link => {
                last.push_str(text);
            }
            _ => self.pieces.push((text.to_string(), style, link)),
        }
    }

    /// Find agents in a literal run, never inside code, URLs or labels. A
    /// name may contain a styled identifier (`rust-engineer #401`), but
    /// must not match just part of one or overlap an existing link.
    fn collect_prose_links(
        &mut self,
        text: &str,
        start: usize,
        codes: &crate::app::AgentCodes,
    ) {
        let identifiers: Vec<_> = identifier_ranges(text)
            .into_iter()
            .map(|r| {
                let linked = self.identifier_link(&text[r.clone()]).is_some();
                (r, linked)
            })
            .collect();
        let agents = codes.find_in(text).into_iter().filter_map(|(agent, _)| {
            let first = identifiers.partition_point(|(id, _)| id.end <= agent.start);
            let blocked = identifiers[first..]
                .iter()
                .take_while(|(id, _)| id.start < agent.end)
                .any(|(id, linked)| *linked || id.start < agent.start || id.end > agent.end);
            (!blocked).then_some(agent)
        });
        let from = self.ranges.len();
        let links = identifiers
            .iter()
            .filter(|(_, linked)| *linked)
            .map(|(r, _)| r.clone());
        self.ranges
            .extend(agents.chain(links).map(|r| start + r.start..start + r.end));
        self.ranges[from..].sort_unstable_by_key(|r| r.start);
    }

    /// Push literal text: each identifier in it as terminal text, unless
    /// it is part of a link or already terminal text.
    fn push_literal(&mut self, text: &str, style: Style) {
        if !self.identifiers || self.link.is_some() || is_terminal_text(style) {
            self.push(text, style);
            return;
        }
        if let (Some(source), Some(codes)) = (self.source, self.codes) {
            if let Some(range) = source_range(source, text) {
                self.collect_prose_links(text, range.start, codes);
            }
            return;
        }
        let mut at = 0;
        for range in identifier_ranges(text) {
            self.push(&text[at..range.start], style);
            let identifier = &text[range.clone()];
            let link = self.identifier_link(identifier);
            let style = terminal_text(self.theme, style);
            self.push_in(link, |parser| parser.push(identifier, style));
            at = range.end;
        }
        self.push(&text[at..], style);
    }

    /// A new link to `url`, when a click may open it (a web or mail
    /// address, a file's `aura-file:` link, a repo's `aura-repo:` or a
    /// channel mention's `aura-channel:`) and it is not inside another
    /// link.
    fn new_link(&mut self, url: &str) -> Option<usize> {
        let openable = is_openable_url(url)
            || file_link_target(url).is_some()
            || repo_link_target(url).is_some()
            || channel_mention::channel_id(url).is_some();
        if self.link.is_some() || !openable {
            return None;
        }
        self.urls.push(Arc::from(url));
        Some(self.urls.len() - 1)
    }

    /// A new link to the GitHub repo or page `token` names ([`repo_link`]),
    /// else to the file it names ([`file_path`]), when identifiers are
    /// found here: in prose, not in a table cell.
    fn identifier_link(&mut self, token: &str) -> Option<usize> {
        if !self.identifiers {
            return None;
        }
        let url = repo_link(token).or_else(|| {
            let (path, line) = file_path(token)?;
            Some(file_link_url(path, line))
        })?;
        self.new_link(&url)
    }

    /// Push what `push` does as part of `link`, if there is one.
    fn push_in(&mut self, link: Option<usize>, push: impl FnOnce(&mut Self)) {
        let outer = self.link;
        self.link = link.or(outer);
        push(self);
        self.link = outer;
    }

    fn parse(&mut self, text: &str, style: Style) {
        let bytes = text.as_bytes();
        let mut literal_start = 0;
        let mut i = 0;
        while i < text.len() {
            match self.inline_at(text, (i, literal_start), style) {
                Some(end) => {
                    i = end;
                    literal_start = end;
                }
                // Skip a whole unmatched delimiter run so `**` can't be
                // re-read as two `*` openers.
                None if matches!(bytes[i], b'*' | b'_' | b'~' | b'`') => {
                    i += run_length(bytes, i);
                }
                None => i += text[i..].chars().next().map_or(1, char::len_utf8),
            }
        }
        self.push_literal(&text[literal_start..], style);
    }

    /// Push the inline element starting at `i`, after the literal text
    /// from `literal_start`, and return where it ends; `None` when none
    /// starts there.
    fn inline_at(
        &mut self,
        text: &str,
        (i, literal_start): (usize, usize),
        style: Style,
    ) -> Option<usize> {
        let (end, element) = match text.as_bytes()[i] {
            b'\\' => escaped_char(text, i).map(|c| (i + 2, Element::Literal(c)))?,
            b'`' => code_span(text, i).map(|(code, end)| (end, Element::Code(code)))?,
            b'*' | b'_' | b'~' => emphasis(text, i)
                .map(|(inner, modifier, end)| (end, Element::Emphasis(inner, modifier)))?,
            b'[' | b'!' => link(text, i).map(|link| (link.end, Element::Link(link)))?,
            b'<' => autolink(text, i).map(|(url, end)| (end, Element::Url(url)))?,
            b'h' | b'H' if self.link.is_none() => {
                bare_url(text, i).map(|(url, end)| (end, Element::Url(url)))?
            }
            _ => return None,
        };
        self.push_literal(&text[literal_start..i], style);
        match element {
            Element::Literal(c) => self.push(c, style),
            Element::Code(code) => {
                let link = self.identifier_link(code);
                let style = code_style(style, self.theme);
                self.push_in(link, |parser| parser.push(code, style));
            }
            Element::Emphasis(inner, modifier) => {
                self.parse(inner, emphasis_style(style, modifier, self.theme));
            }
            Element::Link(link) => self.push_link(&link, style),
            Element::Url(url) => {
                let link = self.new_link(url);
                let style = link_style(style, self.theme);
                self.push_in(link, |parser| parser.push(url, style));
            }
        }
        Some(end)
    }

    /// The label in the link color, then a muted ` (url)` when the URL
    /// is not the label and is one a reader wants to see: a channel
    /// mention shows its `#slug` alone. Both are the one link; the
    /// parentheses are not.
    fn push_link(&mut self, link: &Link<'_>, style: Style) {
        let label_style = link_style(style, self.theme);
        if link.is_image && self.source.is_none() {
            self.push_display("[image] ", style.fg(self.theme.colors.muted));
        }
        let target = self.new_link(link.url);
        if link.label.is_empty() {
            self.push_in(target, |parser| parser.push(link.url, label_style));
            return;
        }
        // Even a label with a rejected destination is not ordinary prose.
        let codes = self.codes.take();
        self.push_in(target, |parser| parser.parse(link.label, label_style));
        self.codes = codes;
        // The destination is present in the source even when the renderer
        // elides it (channel mentions and URLs used as their own label).
        if self.source.is_some() {
            self.push_in(target, |parser| parser.push(link.url, label_style));
            return;
        }
        let shown = channel_mention::channel_id(link.url).is_none();
        if shown && !link.url.is_empty() && link.url != link.label {
            let muted = style.fg(self.theme.colors.muted);
            self.push_display(" (", muted);
            self.push_in(target, |parser| parser.push(link.url, muted));
            self.push_display(")", muted);
        }
    }
}

/// An inline element found in the text.
enum Element<'a> {
    /// An escaped character, drawn as written
    Literal(&'a str),
    Code(&'a str),
    Emphasis(&'a str, Modifier),
    Link(Link<'a>),
    /// A URL that is its own label
    Url(&'a str),
}

struct Link<'a> {
    label: &'a str,
    url: &'a str,
    is_image: bool,
    end: usize,
}

/// `[label](url "title")` or `![alt](url)` starting at `i`.
fn link(text: &str, i: usize) -> Option<Link<'_>> {
    let bytes = text.as_bytes();
    let is_image = bytes[i] == b'!';
    let open = if is_image { i + 1 } else { i };
    if bytes.get(open) != Some(&b'[') {
        return None;
    }
    let label_end = matching(bytes, open, b'[', b']')?;
    if bytes.get(label_end + 1) != Some(&b'(') {
        return None;
    }
    let url_end = matching(bytes, label_end + 1, b'(', b')')?;
    let target = text[label_end + 2..url_end].trim();
    let url = target.split_whitespace().next().unwrap_or(target);
    let url = url
        .strip_prefix('<')
        .and_then(|u| u.strip_suffix('>'))
        .unwrap_or(url);
    Some(Link {
        label: &text[open + 1..label_end],
        url,
        is_image,
        end: url_end + 1,
    })
}

/// Index of the bracket closing the one at `open`, honoring nesting and
/// backslash escapes.
fn matching(bytes: &[u8], open: usize, open_byte: u8, close_byte: u8) -> Option<usize> {
    let mut depth = 0usize;
    let mut j = open;
    while j < bytes.len() {
        match bytes[j] {
            b'\\' => j += 1,
            b if b == open_byte => depth += 1,
            b if b == close_byte => {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

/// `<https://example.com>`: the URL and the index past `>`.
fn autolink(text: &str, i: usize) -> Option<(&str, usize)> {
    let rest = &text[i + 1..];
    let close = rest.find('>')?;
    let url = &rest[..close];
    let is_url = ["http://", "https://", "mailto:"]
        .iter()
        .any(|scheme| url.starts_with(scheme))
        && !url.contains(char::is_whitespace);
    is_url.then_some((url, i + 1 + close + 1))
}
