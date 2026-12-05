//! A notice from the harness as both chats draw it
//! (`docs/design-system.md`, **Notice line**): its kind's label in the
//! secondary gray, then its words in the muted gray with the facts in
//! them ([`facts`]) as terminal text, and each web address a link, a long
//! one shown by its short text ([`short_url`]) while the link goes to the
//! whole address. Later lines, and rows a line wraps to, hang under the
//! first line's words. There is no `* ` before it.

use super::inline::Linked;
use super::urls::bare_url;
use super::{DocText, Rendered};
use crate::app::chat_links::is_openable_url;
use crate::design::terminal_text;
use crate::renderer::text::Measure;
use crate::view::chat::{NoticeView, Span as DocSpan};
use crate::Theme;
use aura_ui::notice::line::{facts, short_url, NoticeText};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::sync::Arc;

/// Between a notice's label and its words.
const LABEL_GAP: &str = "  ";

/// How each part of a notice looks.
#[derive(Debug, Clone, Copy)]
struct Look {
    label: Style,
    text: Style,
    fact: Style,
    link: Style,
}

impl Look {
    fn of(theme: &Theme) -> Self {
        let text = Style::default().fg(theme.colors.muted);
        Self {
            label: Style::default().fg(theme.colors.secondary),
            text,
            fact: terminal_text(theme, text),
            link: text,
        }
    }
}

/// `content`, a notice, as rows `width` columns wide, with where its
/// links fell.
pub(crate) fn notice_rows(content: &str, width: usize, theme: &Theme) -> Rendered {
    let look = Look::of(theme);
    let notice = NoticeText::of(content);
    let label = notice.kind.label();
    let first: Vec<Span<'static>> = label.map_or_else(Vec::new, |label| {
        vec![Span::styled(label, look.label), Span::raw(LABEL_GAP)]
    });
    let hang = label.map_or(0, |label| label.len() + LABEL_GAP.len());
    let hang = vec![Span::raw(" ".repeat(hang))];
    let mut rendered = Rendered::default();
    for (at, line) in notice.lines.iter().enumerate() {
        let lead = if at == 0 { &first } else { &hang };
        let prefixes = (lead.as_slice(), hang.as_slice());
        rendered.wrap(line_linked(line, look), width, prefixes, Measure::GRID);
    }
    if rendered.lines.is_empty() {
        rendered.lines.push(Line::from(first));
    }
    rendered
}

/// `content`, a notice, as the doc's element, its links numbered after
/// the ones `text` holds.
pub(crate) fn notice_view(text: &mut DocText, content: &str, theme: &Theme) -> NoticeView {
    let look = Look::of(theme);
    let notice = NoticeText::of(content);
    let label =
        (notice.kind.label()).map(|label| DocSpan::plain(label, super::doc::style_of(look.label)));
    let lines = (notice.lines.iter())
        .map(|line| text.spans(line_linked(line, look)))
        .collect();
    NoticeView { label, lines }
}

/// One line of a notice as spans: each web address a link, a long one
/// shown short, and the facts of the words between them set apart.
fn line_linked(line: &str, look: Look) -> Linked {
    let mut linked = Linked::default();
    let (mut plain_from, mut i) = (0, 0);
    while i < line.len() {
        let found = (line[i..].starts_with(['h', 'H']))
            .then(|| bare_url(line, i))
            .flatten()
            .filter(|(url, _)| is_openable_url(url));
        let Some((url, end)) = found else {
            i += line[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        };
        words(&mut linked, &line[plain_from..i], look);
        let shown = short_url(url).unwrap_or_else(|| url.to_string());
        linked.spans.push(Span::styled(shown, look.link));
        linked.links.push(Some(linked.urls.len()));
        linked.urls.push(Arc::from(url));
        (plain_from, i) = (end, end);
    }
    words(&mut linked, &line[plain_from..], look);
    linked
}

/// `text`, words with no web address in them, after `linked`'s spans:
/// its facts as terminal text, the rest muted.
fn words(linked: &mut Linked, text: &str, look: Look) {
    let mut from = 0;
    for fact in facts(text) {
        push(linked, &text[from..fact.start], look.text);
        push(linked, &text[fact.clone()], look.fact);
        from = fact.end;
    }
    push(linked, &text[from..], look.text);
}

fn push(linked: &mut Linked, text: &str, style: Style) {
    if !text.is_empty() {
        linked.spans.push(Span::styled(text.to_string(), style));
        linked.links.push(None);
    }
}
