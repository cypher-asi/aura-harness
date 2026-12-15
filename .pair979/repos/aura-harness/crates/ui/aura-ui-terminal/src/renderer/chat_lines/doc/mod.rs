//! The chat as a [`ChatDoc`], for a front end that draws it itself
//! (see [`crate::view::chat`]).
//!
//! A block of the user's or the agent's text becomes elements read with
//! the parsers the terminal's chat uses, and a run of the harness's
//! notices one notice or error a message ([`Element::Notice`] holding its
//! label and lines), each keeping its links. A notice
//! the harness gave the agent, which started a turn, reads as the
//! harness's too: a notice per line [`aura_ui::notice::readable`] gives,
//! never its raw prompt. A message another agent sent through the inbox
//! is the agent's: its headline as an [`Element::Inbox`], then its body
//! once open ([`inbox`]). Every other block (steps, diffs, shell runs,
//! boot consoles) keeps the rows the terminal laid it out in, as one
//! [`Element::Mono`].
//!
//! Blocks are kept by id and revision, so a frame builds only the ones
//! that changed, and a reply being written builds only what is new
//! ([`content::Settled`]).

mod codes;
mod content;
mod inbox;
#[cfg(test)]
mod meta_tests;
#[cfg(test)]
mod notice_tests;
mod owners;
mod source;
#[cfg(test)]
mod tests;

use super::inbox::inbox_parts;
use super::plan_card;
use super::senders::Heading;
use super::timeline::is_notice;
use crate::app::agent_links::AgentCodes;
use crate::app::{CodeCopyHit, ToggleRow};
use crate::components::{Message, MessageRole, PlanCard};
use crate::renderer::markdown::{notice_view, Breaks, DocText};
use crate::view::chat::{BlockRole, ChatBlock, ChatDoc, Element, RowCopy};
use crate::Theme;
use content::{Settled, TextStyle};
use ratatui::style::Style;
use ratatui::text::Line;
use std::collections::HashMap;
use std::sync::Arc;

/// What a block of the chat is built from.
pub(crate) struct BlockSource<'a> {
    /// The id of its first message
    pub(crate) id: u64,
    /// Changes whenever what it shows does
    pub(crate) revision: u64,
    pub(crate) members: &'a [&'a Message],
    /// Who sent it and when, if it opens a group of messages from one
    /// author (see [`super::senders`])
    pub(crate) header: Option<Heading>,
    /// Rows the header takes in `rows`: its line and the gap under it
    /// (see [`super::header`]); 0 with no header
    pub(crate) header_rows: usize,
    /// The turn's model, tokens and cost, when it is the turn's last
    /// block from the agent
    pub(crate) meta: Option<String>,
    /// The block as the terminal laid it out, its header's line first
    /// when it has a header
    pub(crate) rows: &'a [Line<'static>],
    /// The copy buttons drawn in `rows`
    pub(crate) copies: &'a [CodeCopyHit],
    /// The rows of `rows` a click acts on
    pub(crate) toggles: &'a [ToggleRow],
    /// Whether it is open, when it is a plan card
    pub(crate) plan_open: bool,
    /// Its plan's steps as they stand, when it is a plan card of a plan
    /// the app knows: the card follows them ([`PlanCard::follow`])
    pub(crate) plan_steps: Option<&'a [crate::events::TodoView]>,
    /// Who wrote it, by agent id, when one agent did
    pub(crate) author: Option<&'a str>,
}

impl BlockSource<'_> {
    /// The rows the terminal laid out over the block's own: its header's
    /// line, which the front end draws itself from [`Element::Header`],
    /// and the gap under it, which it draws as [`Element::Space`].
    const fn header_rows(&self) -> usize {
        if self.header.is_some() {
            self.header_rows
        } else {
            0
        }
    }

    /// The block's rows as the terminal laid them out, its header's line
    /// left out.
    fn body_rows(&self) -> &[Line<'static>] {
        self.rows.get(self.header_rows()..).unwrap_or_default()
    }
}

/// A block as built, and what a reply being written settled.
#[derive(Debug)]
struct Kept {
    revision: u64,
    block: Arc<ChatBlock>,
    settled: Option<Settled>,
}

/// The chat's blocks as built, kept from frame to frame.
#[derive(Debug, Default)]
pub(crate) struct DocBuilder {
    kept: HashMap<u64, Kept>,
    /// What the kept blocks were built with
    theme: Option<Theme>,
    codes: u64,
}

impl DocBuilder {
    /// The doc of `sources`, in order, building only the blocks that are
    /// new or changed.
    pub(crate) fn build<'a>(
        &mut self,
        sources: impl IntoIterator<Item = BlockSource<'a>>,
        theme: &Theme,
        codes: &AgentCodes,
    ) -> ChatDoc {
        if self.theme.as_ref() != Some(theme) || self.codes != codes.fingerprint() {
            self.kept.clear();
            self.theme = Some(theme.clone());
            self.codes = codes.fingerprint();
        }
        let mut blocks = Vec::new();
        for source in sources {
            blocks.push(self.block(&source, theme, codes));
        }
        if self.kept.len() > blocks.len() {
            self.kept
                .retain(|id, _| blocks.iter().any(|block| block.id == *id));
        }
        ChatDoc { blocks }
    }

    fn block(
        &mut self,
        source: &BlockSource<'_>,
        theme: &Theme,
        codes: &AgentCodes,
    ) -> Arc<ChatBlock> {
        if let Some(kept) = self.kept.get(&source.id) {
            if kept.revision == source.revision {
                return Arc::clone(&kept.block);
            }
        }
        let mut settled = self.kept.remove(&source.id).and_then(|kept| kept.settled);
        let block = Arc::new(build_block(source, &mut settled, theme, codes));
        self.kept.insert(
            source.id,
            Kept {
                revision: source.revision,
                block: Arc::clone(&block),
                settled,
            },
        );
        block
    }
}

/// Who `members` are from, as a block: rows unless it is one message of
/// text or a run of notices, whose web addresses stay links.
pub(in crate::renderer::chat_lines) fn role_of(members: &[&Message]) -> BlockRole {
    match members {
        // A plan card is the agent's, drawn as a card rather than rows.
        [message] if plan_card(message).is_some() => BlockRole::Agent,
        // A notice the harness gave the agent reads as the harness's.
        [message] if message.harness_notice().is_some() => BlockRole::System,
        // Another agent's message reads as an agent's text.
        [message] if message.inbox_fold().is_some() => BlockRole::Agent,
        [message] if !is_rows(message) => match message.role() {
            // A prompt the harness wrote, or another agent's, is never
            // drawn as the user's.
            MessageRole::User if !message.sender_origin().is_user() => BlockRole::System,
            MessageRole::User => BlockRole::User,
            MessageRole::Assistant => BlockRole::Agent,
            MessageRole::System => BlockRole::System,
        },
        [_, _, ..]
            if members
                .iter()
                .all(|message| is_notice(message) && !is_rows(message)) =>
        {
            BlockRole::System
        }
        _ => BlockRole::Rows,
    }
}

/// Whether `message` keeps the rows the terminal laid it out in.
pub(super) fn is_rows(message: &Message) -> bool {
    message.activity_step().is_some()
        || message.shell_run().is_some()
        || message.diff_block().is_some()
        || message.boot_console().is_some()
}

/// The header element `heading` is; its sender's link is set once the
/// block's text has its links ([`codes::link_sender`]).
fn header_of(heading: &Heading) -> Element {
    Element::Header {
        sender: heading.sender.clone(),
        at_ms: heading.at_ms,
        user: heading.user,
        link: None,
    }
}

/// The block `source` shows, a reply being written going on from
/// `settled`.
fn build_block(
    source: &BlockSource<'_>,
    settled: &mut Option<Settled>,
    theme: &Theme,
    codes: &AgentCodes,
) -> ChatBlock {
    let role = role_of(source.members);
    let mut elements: Vec<Element> = source.header.iter().map(header_of).collect();
    // The gap the terminal leaves under the header over rows.
    let gap = source.header_rows().saturating_sub(1);
    elements.extend(std::iter::repeat_n(Element::Space, gap));
    let lone = lone_text(source, theme, codes);
    let mut links = match (role, source.members) {
        (BlockRole::Rows, _) | (_, []) => {
            elements.push(Element::Mono(source.body_rows().to_vec()));
            Vec::new()
        }
        _ if lone.is_some() => {
            let mut text = lone.unwrap_or_default();
            elements.append(&mut text.elements);
            text.links
        }
        (_, [message, ..]) => {
            let mut text = body(source.members, role, settled, theme);
            if matches!(role, BlockRole::User | BlockRole::Agent) {
                codes::link_codes(&mut text, codes, theme);
                owners::own_links(&mut text, source.author);
            }
            elements.reserve(text.elements.len() + 2);
            elements.append(&mut text.elements);
            if !message.attachments().is_empty() {
                let items = crate::view::chat::attachment_items(message.attachments());
                elements.push(Element::Attachments(items));
            }
            push_meta(&mut elements, source.meta.clone());
            text.links
        }
    };
    codes::link_sender(&mut elements, &mut links, codes);
    ChatBlock {
        id: source.id,
        revision: source.revision,
        role,
        elements,
        links,
        copies: row_copies(role, source),
        toggles: row_toggles(role, source),
    }
}

/// The elements of a block of one message drawn its own way: a plan
/// card (and the turn's meta), or a message from another agent's inbox;
/// `None` for any other block.
fn lone_text(source: &BlockSource<'_>, theme: &Theme, codes: &AgentCodes) -> Option<DocText> {
    let [message] = source.members else {
        return None;
    };
    if let Some(card) = plan_card(message) {
        let mut card = PlanCard {
            open: source.plan_open,
            ..card
        };
        card.follow(source.plan_steps.unwrap_or_default());
        let mut elements = vec![Element::PlanCard(card)];
        push_meta(&mut elements, source.meta.clone());
        return Some(DocText {
            elements,
            links: Vec::new(),
        });
    }
    let parts = inbox_parts(message)?;
    let mut text = inbox::inbox_text(message, &parts, theme, codes);
    owners::own_links(&mut text, source.author);
    Some(text)
}

/// Put the turn's `meta` after `elements`, one blank line under them, as
/// the terminal leaves a blank row over its footer, whatever the block
/// ends with. No second blank line when they already end in one.
fn push_meta(elements: &mut Vec<Element>, meta: Option<String>) {
    let Some(meta) = meta else {
        return;
    };
    if !matches!(elements.last(), None | Some(Element::Space)) {
        elements.push(Element::Space);
    }
    elements.push(Element::Meta(meta));
}

/// The copy buttons a block of `role` hands over: those drawn in its
/// rows, when it keeps the terminal's rows.
fn row_copies(role: BlockRole, source: &BlockSource<'_>) -> Vec<RowCopy> {
    if role != BlockRole::Rows {
        return Vec::new();
    }
    let skip = source.header_rows();
    (source.copies.iter())
        .filter_map(|hit| hit.line.checked_sub(skip).map(|row| (row, hit)))
        .map(|(row, hit)| RowCopy {
            row,
            column: hit.x,
            width: hit.width,
        })
        .collect()
}

/// The rows a click acts on that a block of `role` hands over, from the
/// first of its own rows: those of its rows, when it keeps the
/// terminal's rows.
fn row_toggles(role: BlockRole, source: &BlockSource<'_>) -> Vec<usize> {
    if role != BlockRole::Rows {
        return Vec::new();
    }
    let skip = source.header_rows();
    let mut rows: Vec<usize> = (source.toggles.iter())
        .filter_map(|toggle| toggle.line.checked_sub(skip))
        .collect();
    rows.sort_unstable();
    rows.dedup();
    rows
}

/// What `members`, of `role`, say, as elements: a run of notices each in
/// turn, any other block its first message.
fn body(
    members: &[&Message],
    role: BlockRole,
    settled: &mut Option<Settled>,
    theme: &Theme,
) -> DocText {
    let mut text = DocText::default();
    if role == BlockRole::System {
        for member in members {
            match member.harness_notice() {
                Some(lines) => {
                    for line in &lines {
                        let view = notice_view(&mut text, line, theme);
                        text.elements.push(Element::Notice(view));
                    }
                }
                None => notice(&mut text, member.content(), theme),
            }
        }
        return text;
    }
    let Some(message) = members.first() else {
        return text;
    };
    // A reply the user sent shows its quote on one line, as in the grid.
    let content = super::reply_quote::shown(message.content(), message.role());
    let content = content.as_ref();
    let style = |color, breaks| TextStyle {
        base: Style::default().fg(color),
        theme,
        breaks,
    };
    match role {
        BlockRole::Agent if message.is_streaming() => {
            let style = style(theme.colors.text, Breaks::Paragraphs);
            settled
                .get_or_insert_with(Settled::default)
                .extend(content, style)
        }
        _ => {
            *settled = None;
            let moved = message.moved().filter(|_| role == BlockRole::User);
            let style = match role {
                BlockRole::User if moved.is_some() => style(theme.colors.muted, Breaks::Lines),
                BlockRole::User => style(theme.colors.foreground, Breaks::Lines),
                _ => style(theme.colors.text, Breaks::Paragraphs),
            };
            if role != BlockRole::User || !file_card_caption(message) {
                let lines: Vec<&str> = content.lines().collect();
                content::build(&mut text, &lines, style, false);
            }
            if let Some(to) = moved {
                super::moved::add_mark(&mut text, to, theme);
            }
            text
        }
    }
}

/// Whether the whole source is just the chips for the file cards, in order.
/// Match before markdown layout so styled or quoted references remain authored text.
fn file_card_caption(message: &Message) -> bool {
    let attachments = message.attachments();
    if !attachments
        .iter()
        .any(|a| a.kind == crate::events::AttachmentKind::File)
    {
        return false;
    }
    let mut rest = message.content().trim();
    for (index, attachment) in attachments.iter().enumerate() {
        if attachment.label == 0 {
            return false;
        }
        if index > 0 && !rest.starts_with(char::is_whitespace) {
            return false;
        }
        let chip = attachment.kind.chip(attachment.label);
        let Some(after) = rest.trim_start().strip_prefix(chip.as_str()) else {
            return false;
        };
        rest = after;
    }
    rest.is_empty()
}

/// A message from the harness, added to `text`: an error it showed, else
/// a notice (`docs/design-system.md`, **Notice line**), each web address
/// in it a link numbered after those `text` holds.
fn notice(text: &mut DocText, content: &str, theme: &Theme) {
    if let Some(why) = content.strip_prefix(crate::events::ERROR_PREFIX) {
        let link = Style::default().fg(theme.colors.muted);
        let red = Style::default().fg(crate::renderer::failure_color(theme));
        let spans = text.plain_linked(why, (red, link));
        text.elements.push(Element::Error(spans));
        return;
    }
    if content.trim().is_empty() {
        return;
    }
    let view = notice_view(text, content, theme);
    text.elements.push(Element::Notice(view));
}
