//! A message another agent sent through the inbox, as the chat draws it:
//! a headline that opens and closes the message, then, once open, its
//! body as the agent's own text.
//!
//! ```text
//! ▸ ENG19 replied: Check the Vercel deploy after the website moved to
//!   apps/web and the old Next config was dropped
//! ```
//!
//! The fold chevron (`IconView::chevron`, in the icon gray) stands where
//! an envelope stood, so the row reads as something that opens. The
//! sender's code is secondary terminal text, as agent codes are in prose;
//! the verb (`replied`, `assigned`, `wrote`) is `muted` and the subject
//! the chat's `text`. The headline wraps under its first word and is
//! never cut short. Open, the body follows without the header and naming
//! line written for the model, and without its report lines
//! ([`Parts::shown_body`]). The desktop builds its [`Element::Inbox`]
//! from the same [`headline`].
//!
//! A message given to the agent's running turn ([`Message::mail`]) says
//! how it went after its headline (` · added to the running turn`), and
//! open, a muted line of facts comes before its body: who sent it, how it
//! was delivered and when it arrived ([`delivery_facts`]).
//!
//! [`Element::Inbox`]: crate::view::chat::Element::Inbox

use super::message::content_lines;
use super::stream::Laid;
use crate::app::{ToggleRow, ToggleTarget};
use crate::components::{IconView, Message, MessageRole};
use crate::design::{icon_color, terminal_text};
use crate::events::MailDelivery;
use crate::inbox::{parts, Parts};
use crate::renderer::markdown::wrap_spans;
use crate::renderer::text::Measure;
use crate::Theme;
use ratatui::style::Style;
use ratatui::text::Span;

/// `message` taken apart when another agent sent it through the inbox;
/// `None` for any other message.
pub(crate) fn inbox_parts(message: &Message) -> Option<Parts<'_>> {
    message.inbox_fold()?;
    parts(message.content())
}

/// What the headline of `parts` says, in its styles: the sender's code
/// as terminal text, ` replied: ` in muted and the subject in `text`; the
/// first line whole, in `text`, when it names no sender.
pub(crate) fn headline(parts: &Parts<'_>, theme: &Theme) -> Vec<Span<'static>> {
    let subject = Span::styled(
        parts.subject.to_string(),
        Style::default().fg(theme.colors.text),
    );
    let Some(from) = parts.from else {
        return vec![subject];
    };
    vec![
        Span::styled(from.to_string(), terminal_text(theme, Style::default())),
        Span::styled(
            format!(" {}: ", parts.kind.verb()),
            Style::default().fg(theme.colors.muted),
        ),
        subject,
    ]
}

/// The headline of `message`, taken apart as `parts`: [`headline`], then
/// for a message given to a running turn, how that went, muted.
pub(crate) fn mail_headline(
    message: &Message,
    parts: &Parts<'_>,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let mut spans = headline(parts, theme);
    if let Some(delivery) = message.mail_delivery() {
        spans.push(Span::styled(
            format!(" · {}", delivery.outcome()),
            Style::default().fg(theme.colors.muted),
        ));
    }
    spans
}

/// The facts line of `message` once open, when it was given to a running
/// turn: `From COO7, coordinator · delivery: inject · arrived 14:02:33`.
pub(crate) fn mail_facts(message: &Message) -> Option<String> {
    let delivery = message.mail_delivery()?;
    let sender = crate::inbox::sender(message.content());
    Some(delivery_facts(sender, delivery, &message.timestamp_local()))
}

/// Who sent a message (`sender`, as its naming line says), how it was
/// `delivery`ed and when it arrived (`at`, a local time), as one line.
pub(crate) fn delivery_facts(sender: Option<&str>, delivery: MailDelivery, at: &str) -> String {
    let from = sender.map_or_else(
        || "From an agent".to_string(),
        |from| format!("From {from}"),
    );
    format!("{from} · delivery: {} · arrived {at}", delivery.mode())
}

/// The lines of `message`, taken apart as `parts`: its headline after
/// the fold chevron, wrapped to `width` under its first word, every row
/// of it opening or closing the message; then its body once open.
pub(super) fn inbox_lines(
    message: &Message,
    parts: &Parts<'_>,
    (width, measure): (usize, Measure),
    theme: &Theme,
) -> (Laid, Vec<ToggleRow>) {
    let open = message.is_expanded();
    let chevron = IconView::chevron(open, icon_color(theme));
    let first = [chevron.span(measure.icons(), Style::default())];
    let rest = [Span::raw(" ".repeat(chevron.width()))];
    let lines = wrap_spans(
        &mail_headline(message, parts, theme),
        width,
        (&first, &rest),
        Measure::GRID,
    );
    let toggles = (0..lines.len())
        .map(|line| ToggleRow {
            line,
            target: ToggleTarget::Step(message.version().0),
            open,
        })
        .collect();
    let mut laid = Laid::of(lines);
    if let Some(facts) = mail_facts(message).filter(|_| open) {
        // Flush with the body under it.
        let muted = [Span::styled(facts, Style::default().fg(theme.colors.muted))];
        let rows = wrap_spans(&muted, width, (&[], &[]), Measure::GRID);
        laid.add(Laid::of(rows));
    }
    let body = parts.shown_body();
    if open && !body.is_empty() {
        laid.add(content_lines(
            &body,
            MessageRole::Assistant,
            (width, measure),
            theme,
        ));
    }
    (laid, toggles)
}

#[cfg(test)]
#[path = "inbox_tests.rs"]
mod tests;
