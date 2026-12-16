//! The lines of one chat message.

use super::stream::Laid;
use crate::components::{Message, MessageRole, MoreSection};
use crate::renderer::activity::{activity_lines, Marks, Shown};
use crate::renderer::boot::{boot_copy, boot_lines};
use crate::renderer::command::shell_lines;
use crate::renderer::diff::diff_message_lines;
use crate::renderer::markdown::{notice_rows, parse_content_segments, ContentSegment};
use crate::renderer::segments::{
    linked_prefixed_lines, message_style, prefixed_lines, render_code_segment, render_text_segment,
};
use crate::renderer::text::Measure;
use crate::renderer::MoreRows;
use crate::Theme;

/// The lines of one chat message, whether each is prose, the copy
/// buttons of its code blocks, and its rows that show more of a part cut
/// short. What the user sent and the agent's replies are laid out as
/// text; the harness's notices are notice lines, its errors follow a `✗`.
pub(super) fn message_lines(
    message: &Message,
    (width, measure): (usize, Measure),
    theme: &Theme,
    spinner: &str,
) -> (Laid, MoreRows) {
    let alone = |lines| (Laid::of(lines), MoreRows::new());
    let with_more = |(lines, more)| (Laid::of(lines), more);
    if let Some(activity) = message.activity_step() {
        return with_more(activity_lines(
            activity,
            Shown::of(message),
            None,
            Marks {
                spinner,
                hosted: measure.icons(),
            },
            width,
            theme,
        ));
    }
    if let Some(run) = message.shell_run() {
        return alone(shell_lines(run, &message.timestamp_local(), width, theme));
    }
    if let Some(block) = message.diff_block() {
        let more = message.more_lines(MoreSection::Diff);
        return with_more(diff_message_lines(block, more, width, theme));
    }
    if let Some(console) = message.boot_console() {
        let expanded = message.is_expanded();
        let size = (width, measure.icons());
        let (lines, more) = boot_lines(console, expanded, spinner, size, theme);
        let copy = boot_copy(console, width).into_iter().collect();
        let laid = Laid {
            codes: copy,
            ..Laid::of(lines)
        };
        return (laid, more);
    }
    if let Some(laid) = harness_lines(message, width, theme) {
        return (laid, MoreRows::new());
    }
    // A reply shows its quote on one line; a message sent to another
    // channel is greyed with its marker.
    let content = super::reply_quote::shown(message.content(), message.role());
    let laid = content_lines(&content, message.role(), (width, measure), theme);
    let laid = match message.moved() {
        Some(to) => super::moved::moved_laid(laid, to, theme),
        None => laid,
    };
    (laid, MoreRows::new())
}

/// The lines of a message from the harness: an error it showed, a notice
/// it gave the agent ([`harness_notice_lines`]), or a notice it put in the
/// chat (`docs/design-system.md`, **Notice line**); `None` for any other
/// message, and for a system message holding fenced code, which is laid
/// out as text.
fn harness_lines(message: &Message, width: usize, theme: &Theme) -> Option<Laid> {
    if let Some(why) = error_text(message) {
        return Some(linked(error_lines(why, width, theme)));
    }
    if let Some(lines) = message.harness_notice() {
        return Some(harness_notice_lines(&lines, width, theme));
    }
    let content = message.content();
    let notice = message.role() == MessageRole::System
        && !content.trim().is_empty()
        && !content.contains("```");
    notice.then(|| notice_laid(content, width, theme))
}

/// A notice laid out as a block with no prose rows or copy buttons.
pub(super) fn notice_laid(content: &str, width: usize, theme: &Theme) -> Laid {
    let rendered = notice_rows(content, width, theme);
    linked((rendered.lines, rendered.links))
}

/// The lines of the text a message of `role` says, whether each is prose,
/// the copy buttons of its code blocks and its links: fenced code set
/// apart from the text around it.
pub(super) fn content_lines(
    content: &str,
    role: MessageRole,
    (width, measure): (usize, Measure),
    theme: &Theme,
) -> Laid {
    let (prompt, prompt_color, msg_color) = message_style(role, theme);
    let mut laid = Laid::default();
    for (i, segment) in parse_content_segments(content).into_iter().enumerate() {
        let mut part = Laid::default();
        match segment {
            ContentSegment::Text(text) => {
                let (prose, links) = render_text_segment(
                    &mut part.lines,
                    &text,
                    (role, i == 0),
                    width,
                    theme,
                    measure,
                );
                part.prose = prose;
                part.links = links;
            }
            ContentSegment::CodeBlock { language, code } => {
                if i == 0 && !prompt.is_empty() {
                    part.lines.extend(prefixed_lines(
                        (prompt, prompt_color),
                        "",
                        msg_color,
                        width,
                        Measure::GRID,
                    ));
                }
                part.codes.extend(render_code_segment(
                    &mut part.lines,
                    (&language, &code),
                    (width, measure.icons()),
                    theme,
                ));
            }
        }
        laid.add(part);
    }
    laid
}

/// Lines and the links on them, laid out as a block with no prose rows
/// or copy buttons.
fn linked((lines, links): (Vec<ratatui::text::Line<'static>>, Vec<crate::app::LinkHit>)) -> Laid {
    Laid {
        links,
        ..Laid::of(lines)
    }
}

/// A notice the harness gave the agent, which started a turn, drawn as
/// the notice lines `readable` holds (one per thing it reports; see
/// [`aura_ui::notice::readable`]) rather than as the user's message.
fn harness_notice_lines(readable: &[String], width: usize, theme: &Theme) -> Laid {
    let mut laid = Laid::default();
    for line in readable {
        laid.add(notice_laid(line, width, theme));
    }
    laid
}

/// Before an error in the chat, in the Stop button's red.
pub(in crate::renderer) const ERROR_PROMPT: &str = "✗ ";

/// The lines of an error `why`: `✗ ` then the reason, in the Stop
/// button's red, each web address in it a link.
fn error_lines(
    why: &str,
    width: usize,
    theme: &Theme,
) -> (Vec<ratatui::text::Line<'static>>, Vec<crate::app::LinkHit>) {
    let red = crate::renderer::failure_color(theme);
    linked_prefixed_lines((ERROR_PROMPT, red), why, red, width, theme)
}

/// What an error the harness showed in the chat (a system message made
/// by `UiCommand::ShowError`) says, past its `error: ` prefix.
fn error_text(message: &Message) -> Option<&str> {
    if message.role() != MessageRole::System {
        return None;
    }
    message.content().strip_prefix(crate::events::ERROR_PREFIX)
}
