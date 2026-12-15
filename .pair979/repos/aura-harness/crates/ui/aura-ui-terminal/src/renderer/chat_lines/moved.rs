//! A message the user moved to another channel, as the chat it left
//! shows it: its text greyed, and under it `↪ moved to #slug`, the slug a
//! link that opens the channel. The grid's lines and the doc a front end
//! draws carry the same mark.

use super::stream::Laid;
use crate::app::LinkHit;
use crate::events::MovedTo;
use crate::renderer::markdown::DocText;
use crate::view::chat::{Element, Span as DocSpan, SpanStyle};
use crate::Theme;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use std::sync::Arc;
use unicode_width::UnicodeWidthStr;

/// What a moved message's mark reads before the channel's `#slug`.
pub(crate) const MOVED_MARK: &str = "↪ moved to ";

/// The link that opens channel `id`, as a `#` mention's does.
fn channel_link_url(id: &str) -> Arc<str> {
    Arc::from(aura_ui::channel_mention::link_url(id))
}

/// `laid`, a moved message's lines, greyed, with its mark under them.
pub(super) fn moved_laid(mut laid: Laid, to: &MovedTo, theme: &Theme) -> Laid {
    let muted = theme.colors.muted;
    for line in &mut laid.lines {
        for span in &mut line.spans {
            span.style = span.style.fg(muted);
        }
    }
    let slug = format!("#{}", to.slug);
    let style = Style::default().fg(muted).add_modifier(Modifier::ITALIC);
    let mark = Line::from(vec![
        Span::styled(MOVED_MARK, style),
        Span::styled(slug.clone(), Style::default().fg(muted)),
    ]);
    let hit = LinkHit {
        line: 0,
        x: u16::try_from(MOVED_MARK.width()).unwrap_or(u16::MAX),
        width: u16::try_from(slug.width()).unwrap_or(u16::MAX),
        link: 0,
        url: channel_link_url(&to.channel_id),
    };
    laid.add(Laid {
        links: vec![hit],
        ..Laid::of(vec![mark])
    });
    laid
}

/// Add a moved message's mark to `text`, its elements already greyed.
pub(super) fn add_mark(text: &mut DocText, to: &MovedTo, theme: &Theme) {
    let muted = SpanStyle {
        fg: Some(theme.colors.muted),
        ..SpanStyle::default()
    };
    let link = text.links.len();
    text.links.push(channel_link_url(&to.channel_id));
    text.elements.push(Element::Paragraph(vec![
        DocSpan {
            text: MOVED_MARK.to_string(),
            style: SpanStyle {
                italic: true,
                ..muted
            },
            link: None,
        },
        DocSpan {
            text: format!("#{}", to.slug),
            style: muted,
            link: Some(link),
        },
    ]));
}
