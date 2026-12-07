//! Styled spans for what is typed and for the prompt before it.

use crate::components::selected_style;
use crate::Theme;
use ratatui::{
    style::{Modifier, Style},
    text::Span,
};
use std::ops::Range;

/// Overlay link ink on the original draft, retaining the chips' and commands'
/// other attributes. Ranges from independent recognizers may overlap.
pub(super) fn draft_spans<'a>(text: &'a str, theme: &Theme, app: &crate::App) -> Vec<Span<'a>> {
    let spans = chat_spans(text, theme, &app.input_chips());
    let mut links = crate::renderer::markdown::source_link_ranges(text, theme, app.agent_codes());
    links.extend(app.resolved_input_mentions(text));
    if links.is_empty() {
        return spans;
    }
    links.sort_unstable_by_key(|r| r.start);
    let mut links = links.into_iter().peekable();
    let mut out = Vec::with_capacity(spans.len());
    let mut at = 0;
    for span in spans {
        let end = at + span.content.len();
        while at < end {
            let Some(link) = links.peek() else {
                out.push(Span::styled(&text[at..end], span.style));
                at = end;
                break;
            };
            if link.end <= at {
                links.next();
                continue;
            }
            let (next, style) = if at < link.start {
                (link.start.min(end), span.style)
            } else {
                (link.end.min(end), span.style.fg(theme.colors.success))
            };
            out.push(Span::styled(&text[at..next], style));
            at = next;
        }
    }
    out
}

/// Styled prose with `/plan` words in the mode badge's color.
pub(in crate::renderer) fn chat_spans<'a>(
    text: &'a str,
    theme: &Theme,
    live: &[String],
) -> Vec<Span<'a>> {
    let ranges = crate::app::plan_ranges(text);
    if ranges.is_empty() {
        return prose_spans(text, theme, live);
    }
    let accent = Style::default().fg(theme.colors.success);
    let mut spans = Vec::new();
    let mut last = 0;
    for range in ranges {
        spans.extend(prose_spans(&text[last..range.start], theme, live));
        spans.push(Span::styled(&text[range.clone()], accent));
        last = range.end;
    }
    spans.extend(prose_spans(&text[last..], theme, live));
    spans
}

/// Typed text in the reply color, with `@path` mentions and the `#slug`
/// of each channel picked for the draft (among `live`) picked out, and
/// each attachment token (an `[image N]` or `[file N]` among `live`, the
/// chips of the attachments waiting) in the accent, so it is clear what
/// will be attached. A chip typed with nothing under it is plain text.
/// Both are underlined: a front end that draws the text itself shades
/// underlined spans as chips.
pub(in crate::renderer) fn prose_spans<'a>(
    text: &'a str,
    theme: &Theme,
    live: &[String],
) -> Vec<Span<'a>> {
    let plain = Style::default().fg(theme.colors.text);
    let mention = Style::default()
        .fg(theme.colors.foreground)
        .add_modifier(Modifier::UNDERLINED);
    let token = crate::design::attachment_token(theme).add_modifier(Modifier::UNDERLINED);
    let mut spans = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let at_word_start = i == 0 || text[..i].ends_with(char::is_whitespace);
        let (token_len, style) = if at_word_start && rest.starts_with('@') && rest.len() > 1 {
            (
                rest.find(char::is_whitespace).unwrap_or(rest.len()),
                mention,
            )
        } else if at_word_start && rest.starts_with('#') {
            (
                picked_channel_len(rest, live),
                mention.fg(theme.colors.success),
            )
        } else {
            (live_chip_len(rest, live), token)
        };
        if token_len == 0 {
            i += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        if start < i {
            spans.push(Span::styled(&text[start..i], plain));
        }
        spans.push(Span::styled(&text[i..i + token_len], style));
        i += token_len;
        start = i;
    }
    if start < text.len() {
        spans.push(Span::styled(&text[start..], plain));
    }
    spans
}

/// `spans` with the chars `selected` of their text in the selection's
/// colors, split where the selection starts and ends; a chip keeps its
/// underline.
pub(super) fn select_spans<'a>(
    spans: Vec<Span<'a>>,
    selected: &Range<usize>,
    theme: &Theme,
) -> Vec<Span<'a>> {
    let mut out = Vec::with_capacity(spans.len() + 2);
    let mut at = 0;
    for span in spans {
        let len = span.content.chars().count();
        let (from, to) = (at, at + len);
        at = to;
        if to <= selected.start || from >= selected.end {
            out.push(span);
            continue;
        }
        let byte = |chars: usize| {
            let chars = chars.clamp(from, to) - from;
            (span.content.char_indices())
                .nth(chars)
                .map_or(span.content.len(), |(byte, _)| byte)
        };
        let (start, end) = (byte(selected.start), byte(selected.end));
        let text = span.content.as_ref();
        let pieces = [
            (text.get(..start), span.style),
            (text.get(start..end), selected_style(span.style, theme)),
            (text.get(end..), span.style),
        ];
        for (piece, style) in pieces {
            if let Some(piece) = piece.filter(|piece| !piece.is_empty()) {
                out.push(Span::styled(piece.to_owned(), style));
            }
        }
    }
    out
}

/// Length of the `#slug` word at the start of `text`, its trailing
/// punctuation left out, when it is one of `live`, a channel picked for
/// the draft; else 0. A `#` typed without a pick stays plain text.
fn picked_channel_len(text: &str, live: &[String]) -> usize {
    let word = text.split(char::is_whitespace).next().unwrap_or_default();
    let name = word.trim_end_matches([',', '.', ':', ';', '!', '?', ')', '"', '\'']);
    if name.len() > 1 && live.iter().any(|chip| chip == name) {
        name.len()
    } else {
        0
    }
}

/// Length of an `[image N]` or `[file N]` chip at the start of `text`
/// that is one of `live`, or 0.
fn live_chip_len(text: &str, live: &[String]) -> usize {
    let len = ["[image ", "[file "]
        .iter()
        .find_map(|prefix| {
            let rest = text.strip_prefix(prefix)?;
            let digits = rest.chars().take_while(char::is_ascii_digit).count();
            (digits > 0 && rest[digits..].starts_with(']')).then(|| prefix.len() + digits + 1)
        })
        .unwrap_or(0);
    let is_live = text
        .get(..len)
        .is_some_and(|chip| live.iter().any(|l| l == chip));
    if len > 0 && is_live {
        len
    } else {
        0
    }
}

/// `[user@host dir]$ ` with the user in the success color and `@host` muted;
/// any other prompt is drawn in `color`.
pub(in crate::renderer) fn prompt_spans<'a>(
    prompt: &'a str,
    color: ratatui::style::Color,
    theme: &Theme,
) -> Vec<Span<'a>> {
    let plain = || vec![Span::styled(prompt, Style::default().fg(color))];
    let Some(body) = prompt.strip_prefix('[') else {
        return plain();
    };
    let Some(at) = body.find('@') else {
        return plain();
    };
    let host_end = body[at..].find(' ').map_or(body.len(), |i| at + i);
    vec![
        Span::styled("[", Style::default().fg(color)),
        Span::styled(&body[..at], Style::default().fg(theme.colors.success)),
        Span::styled(&body[at..host_end], Style::default().fg(theme.colors.muted)),
        Span::styled(&body[host_end..], Style::default().fg(color)),
    ]
}
