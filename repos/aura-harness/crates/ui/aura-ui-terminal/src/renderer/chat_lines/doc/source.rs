//! The chat's blocks as the line cache last laid them out, as sources of
//! the doc.

use super::{BlockSource, DocBuilder};
use crate::app::{CodeCopyHit, ToggleRow};
use crate::components::Message;
use crate::events::ChannelPostView;
use crate::renderer::chat_lines::timeline::{block_runs, interleave_posts, post_message};
use crate::renderer::chat_lines::ChatLineCache;
use crate::renderer::segments::reply_meta;
use crate::view::chat::ChatDoc;
use crate::Theme;
use std::collections::VecDeque;

impl ChatLineCache {
    /// The chat as a doc: the blocks of the last [`Self::update`], made
    /// from `messages` and `posts` as it made them, each built by
    /// `builder` unless it has not changed since. A block is headed as
    /// the line cache headed it.
    pub(crate) fn chat_doc(
        &self,
        (messages, posts): (&VecDeque<Message>, &[ChannelPostView]),
        builder: &mut DocBuilder,
        theme: &Theme,
    ) -> ChatDoc {
        let history = self.history(messages);
        let posts: &[ChannelPostView] = if self.terminal { &[] } else { posts };
        let post_messages: Vec<Message> = posts.iter().map(post_message).collect();
        let shown = interleave_posts(history, posts, &post_messages);
        let runs = block_runs(&shown);
        let places = self.places(&shown, &runs);
        let sources = runs.iter().zip(&places).filter_map(|(run, place)| {
            let members = shown.get(run.clone())?;
            let id = members.first()?.version().0;
            let laid = self.entries.get(&id)?;
            Some(BlockSource {
                id,
                revision: laid.revision,
                members,
                header: laid.header.as_ref().map(|header| header.heading().clone()),
                header_rows: laid
                    .header
                    .as_ref()
                    .map_or(0, super::super::header::Header::rows),
                meta: place.meta.and_then(meta_text),
                rows: &laid.lines,
                copies: &laid.codes,
                toggles: &laid.toggles,
                plan_open: laid.plan_open.unwrap_or(false),
                plan_steps: (laid.plan_open.and(members.first()))
                    .and_then(|card| self.plans.card_steps(card)),
                author: laid.author.as_deref(),
            })
        });
        builder.build(sources, theme, &self.codes)
    }

    /// The copy buttons drawn in block `key` as last laid out, `line`
    /// counted from its first row.
    pub(crate) fn copies_of(&self, key: u64) -> &[CodeCopyHit] {
        self.entries.get(&key).map_or(&[], |block| &block.codes)
    }

    /// What row `row` of block `key`'s own rows does when clicked, as
    /// last laid out: its rows counted after its header's, as the doc
    /// hands them over ([`crate::view::chat::ChatBlock::toggles`]).
    pub(crate) fn toggle_in(&self, key: u64, row: usize) -> Option<ToggleRow> {
        let block = self.entries.get(&key)?;
        let header = (block.header.as_ref()).map_or(0, super::super::header::Header::rows);
        let line = header.checked_add(row)?;
        block
            .toggles
            .iter()
            .find(|toggle| toggle.line == line)
            .copied()
    }

    /// Whether block `key` is a plan card laid out open last time, `None`
    /// when it is no plan card or was not laid out.
    pub(crate) fn plan_open_of(&self, key: u64) -> Option<bool> {
        self.entries.get(&key)?.plan_open
    }

    /// The block at `row` of the chat as last laid out, how many of its
    /// rows come before it and how many it takes. A block takes the gap
    /// above it, the first one's at the chat's top included, so the rows
    /// of a chat scroll through one block or the next and none between.
    pub(crate) fn block_at_row(&self, row: usize) -> Option<(u64, usize, usize)> {
        let gap = self.block_gap();
        let mut at = 0;
        for key in &self.order {
            let Some(block) = self.entries.get(key) else {
                continue;
            };
            let end = at + gap + block.lines.len();
            if row < end {
                return Some((*key, row - at, end - at));
            }
            at = end;
        }
        None
    }

    /// The key of the last block that is a message the user sent, as of
    /// the last update.
    pub(crate) fn last_user_block(&self) -> Option<u64> {
        (self.order.iter().rev())
            .find(|key| self.entries.get(*key).is_some_and(|block| block.user))
            .copied()
    }
}

/// The footer of `reply`, the turn's latest: `model · 1.6M tok · $0.998`.
fn meta_text(reply: &Message) -> Option<String> {
    let parts = reply_meta(reply.model(), reply.usage(), reply.sources());
    (!parts.is_empty()).then(|| parts.join(" \u{b7} "))
}
