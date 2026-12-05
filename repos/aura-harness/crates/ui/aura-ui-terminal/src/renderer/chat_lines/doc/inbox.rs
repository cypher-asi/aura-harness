//! A message another agent sent through the inbox as the chat's
//! elements: its headline as an [`Element::Inbox`], which the front end
//! wraps and opens or closes, then its body, once open, as the agent's
//! text (see `chat_lines::inbox`).

use super::codes;
use super::content::{self, TextStyle};
use crate::app::agent_links::AgentCodes;
use crate::components::Message;
use crate::inbox::Parts;
use crate::renderer::chat_lines::inbox::headline;
use crate::renderer::markdown::{style_of, Breaks, DocText};
use crate::view::chat::{Element, Span};
use crate::Theme;
use ratatui::style::Style;

/// The elements of `message`, taken apart as `parts`: its headline, then
/// its body when it is open, agent codes in it made links.
pub(super) fn inbox_text(
    message: &Message,
    parts: &Parts<'_>,
    theme: &Theme,
    codes: &AgentCodes,
) -> DocText {
    let open = message.is_expanded();
    let spans = headline(parts, theme)
        .into_iter()
        .map(|span| Span::plain(span.content.into_owned(), style_of(span.style)))
        .collect();
    let mut text = DocText::default();
    text.elements.push(Element::Inbox { open, spans });
    if !open {
        return text;
    }
    let body = parts.shown_body();
    let lines: Vec<&str> = body.lines().collect();
    let style = TextStyle {
        base: Style::default().fg(theme.colors.text),
        theme,
        breaks: Breaks::Paragraphs,
    };
    content::build(&mut text, &lines, style, false);
    codes::link_codes(&mut text, codes, theme);
    text
}

#[cfg(test)]
#[path = "inbox_tests.rs"]
mod tests;
