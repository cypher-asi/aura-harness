//! Chat lines for each message, kept between frames.

mod codes;
pub(crate) mod doc;
mod file_owners;
mod group;
mod header;
mod inbox;
mod layout;
mod live_groups;
mod message;
mod moved;
mod notes;
mod plan_card;
mod reply_quote;
mod reply_source;
mod rows;
pub(crate) mod senders;
mod stream;
mod timeline;
mod turn_records;

use super::activity::{
    activity_lines, running_tool_lines, Marks, Shown, StepNumber, StepTally, ToolParts,
};
use super::text::Measure;
use super::MoreRows;
use crate::app::{CodeCopyHit, ImageHit, LinkHit, ToggleRow};
use crate::components::{syntax, Activity, Message};
use crate::events::{ChannelPostView, PlanView};
use crate::Theme;
use group::KeptSteps;
use layout::{Layout, Stale, PARALLEL_BLOCKS};
use message::content_lines;
pub(crate) use plan_card::{is_plan_card, plan_card, plan_card_open};
use plan_card::{newest_plan_card, LivePlans};
use ratatui::text::Line;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;
use stream::Settled;
pub(crate) use timeline::post_block_key;
use timeline::{block_runs, interleave_posts, post_message, turn_places};
pub(crate) use turn_records::RecordsState;

/// How the groups of agent steps in the chat are shown.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GroupState<'a> {
    /// Groups the user opened (`true`) or closed, by first message id
    pub open: &'a HashMap<u64, bool>,
    /// Whether groups the user left alone are open (`Ctrl+O`)
    pub expand_all: bool,
    /// Whether a turn is in flight, so the last group may still grow
    pub turn_live: bool,
    /// Plan cards the user opened (`true`) or folded, by the id of their
    /// `create_plan` message; the rest follow [`plan_card_open`]
    pub plans: &'a HashMap<u64, bool>,
    /// The kernel records the open `records for this turn` rows list, and
    /// which of those rows are open; `None` lists none
    pub records: Option<turn_records::RecordsState<'a>>,
}

/// Where a block falls in its turn: everything from one prompt to the next.
#[derive(Debug, Clone, Copy)]
struct TurnPlace<'a> {
    /// The turn's latest reply, when the block is the turn's last from
    /// the agent. Its model, tokens, cost and who paid for them are drawn
    /// as one line after the block.
    meta: Option<&'a Message>,
    /// Number of the block's first step, counted from 1 across the turn
    first_step: usize,
    /// When the turn's prompt was sent, in Unix milliseconds
    started_ms: u64,
    /// When the next turn's prompt was sent, if one was: where the
    /// turn's records end
    ended_ms: Option<u64>,
}

impl TurnPlace<'_> {
    /// A block outside any turn.
    const fn alone() -> Self {
        Self {
            meta: None,
            first_step: 1,
            started_ms: 0,
            ended_ms: None,
        }
    }
}

impl Hash for TurnPlace<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // A reply's version changes with what its footer is drawn from,
        // so the footer is only formatted when the block is drawn.
        self.meta.map(Message::version).hash(state);
        self.first_step.hash(state);
        self.started_ms.hash(state);
        // `ended_ms` is left out: a new prompt would lay the whole last
        // turn out again. It only picks the records a block lists, which
        // its revision covers ([`turn_records::StepRecords`]).
    }
}

/// The lines each chat block is drawn as, so a frame only formats the
/// blocks that are new or changed since the last one. A block is one
/// message, or a run of agent steps drawn as a group.
#[derive(Debug, Default)]
pub struct ChatLineCache {
    /// Whether this draws the terminal pane (only shell commands) rather
    /// than the chat (everything else)
    terminal: bool,
    /// Shell prompt the terminal pane's commands are drawn after
    prompt: String,
    /// Text width the cached lines were wrapped to
    width: usize,
    /// Theme the cached lines were styled with
    theme: Option<Theme>,
    /// Agent codes the cached lines made links of
    codes: std::sync::Arc<crate::app::agent_links::AgentCodes>,
    /// Lines per block, by the id of its first message
    entries: HashMap<u64, BlockLines>,
    /// Blocks in conversation order, as of the last update
    order: Vec<u64>,
    /// What the updates laid out since asked, for frame notes
    notes: crate::app::LayoutNotes,
    /// What the headers call the chat's agent and the user
    names: senders::Names,
    /// The time headers are read at, set by tests; the clock's otherwise
    clock: Option<chrono::DateTime<chrono::FixedOffset>>,
    /// The animation frame a plan card being written shimmers at
    frame: usize,
    /// The steps of the plans the app knows, which plan cards follow
    plans: Arc<LivePlans>,
}

/// One block of the chat as drawn.
#[derive(Debug)]
pub(crate) struct BlockLines {
    /// What the block was drawn from
    revision: u64,
    /// How much highlighting was done later ([`syntax::colored`]) before
    /// the block was drawn with code plain while it was, so it is drawn
    /// again once that moves
    plain: Option<u64>,
    /// Whether the block is a message the user sent
    pub user: bool,
    /// The block's lines
    pub lines: Vec<Line<'static>>,
    /// Rows that expand or collapse something, `line` counted from the
    /// block's first line
    pub toggles: Vec<ToggleRow>,
    /// Image thumbnails, `line` counted from the block's first line
    pub images: Vec<ImageHit>,
    /// Copy buttons of code blocks, `line` counted from the block's first
    /// line
    pub codes: Vec<CodeCopyHit>,
    /// The rows of links a click opens, `line` counted from the block's
    /// first line, `x` in display columns, links numbered from 0 in the
    /// block
    pub links: Vec<LinkHit>,
    /// Whether each line is prose, the user's or the agent's flowing text:
    /// `Some` of the columns its marker, quote bar or indent takes. Lines
    /// past the end are not.
    pub prose: Vec<Option<u16>>,
    /// How much of a reply that is still streaming is laid out for good
    settled: Option<Settled>,
    /// The line naming who opened a group of messages and when, which
    /// the block starts with when it opens one
    header: Option<header::Header>,
    /// The steps of a group still running, by the id of each step's
    /// message, so its next frame lays out only the steps that changed
    steps: HashMap<u64, StepLines>,
    /// Whether the block, when it is a plan card, was laid out open
    plan_open: Option<bool>,
    /// Who wrote it, by agent id, when one agent did
    author: Option<String>,
}

impl BlockLines {
    /// The avatar beside the block's header, when it opens a group of one
    /// author's messages: its first line is then the group's header.
    pub(crate) fn avatar(&self) -> Option<&aura_ui::avatar::Avatar> {
        self.header.as_ref().map(header::Header::avatar)
    }
}

/// One step of a live group as drawn. A group grows while its turn runs,
/// and is laid out again every frame for its spinner and clocks; a step
/// that is done looks the same from frame to frame, so its lines and its
/// part of the group's summary (which parse the call's arguments, up to
/// hundreds of KB for a write) are kept.
#[derive(Debug)]
struct StepLines {
    /// The step's message version, which every change to it moves
    version: (u64, u64),
    /// What the step adds to the group's summary line
    tally: StepTally,
    /// The step's lines, its rows that show more and the number they were
    /// drawn with, or `None` while it runs, as its spinner and clock
    /// change every frame
    lines: Option<(Option<StepNumber>, Vec<Line<'static>>, MoreRows)>,
    /// What a running tool step is drawn from besides its header, and the
    /// number it was drawn with
    running: Option<(Option<StepNumber>, ToolParts)>,
}

impl StepLines {
    fn new(member: &Message, step: &Activity) -> Self {
        Self {
            version: member.version(),
            tally: StepTally::of(step),
            lines: None,
            running: None,
        }
    }

    /// What `kept` had of `member` when it has not changed since, else a
    /// fresh start.
    fn take(kept: Option<&mut KeptSteps>, member: &Message, step: &Activity) -> Self {
        kept.and_then(|kept| kept.remove(&member.version().0))
            .filter(|before| before.version == member.version())
            .unwrap_or_else(|| Self::new(member, step))
    }

    /// The lines of `step`, `member`'s, numbered `number`: the ones kept
    /// when it was drawn the same way before, else laid out afresh and
    /// kept when `keeping`. A finished step keeps its lines; a running
    /// tool keeps all but its header, which turns the spinner and counts
    /// the seconds.
    fn draw(
        &mut self,
        (member, step): (&Message, &Activity),
        number: Option<StepNumber>,
        keeping: bool,
        (width, theme, marks): (usize, &Theme, Marks<'_>),
    ) -> (Vec<Line<'static>>, MoreRows) {
        if let Some((drawn_as, lines, more)) = &self.lines {
            if *drawn_as == number {
                return (lines.clone(), more.clone());
            }
        }
        let shown = Shown::of(member);
        let ((lines, more), plain) = syntax::noting_plain(|| match step {
            Activity::Tool(tool) if keeping && step.is_running() => {
                let parts = match self.running.take() {
                    Some((drawn_as, parts)) if drawn_as == number => parts,
                    _ => ToolParts::of(tool, shown, number, width, theme),
                };
                let drawn = running_tool_lines(tool, &parts, number, marks, width, theme);
                self.running = Some((number, parts));
                drawn
            }
            _ => activity_lines(step, shown, number, marks, width, theme),
        });
        // Code drawn plain is drawn again until it is highlighted.
        if plain {
            self.running = None;
        } else if keeping && !step.is_running() {
            self.lines = Some((number, lines.clone(), more.clone()));
        }
        (lines, more)
    }
}

impl ChatLineCache {
    /// A cache for the terminal pane, which draws only shell commands.
    pub(crate) fn terminal() -> Self {
        Self {
            terminal: true,
            ..Self::default()
        }
    }

    /// Draw commands after `prompt`, redrawing them all if it changed.
    pub(crate) fn set_prompt(&mut self, prompt: &str) {
        if self.prompt != prompt {
            prompt.clone_into(&mut self.prompt);
            self.entries.clear();
        }
    }

    /// Lay what animates out at animation frame `frame` from the next
    /// [`Self::update`] on: a plan card being written shimmers. It is a
    /// live block, laid out again every frame anyway.
    pub(crate) const fn set_frame(&mut self, frame: usize) {
        self.frame = frame;
    }

    /// Lay plan cards over the steps of `plans` from the next
    /// [`Self::update`] on: the plans the app knows, the one the agent on
    /// screen works to first. Kept as they were while their steps stand
    /// still; a card whose plan's steps moved is laid out again.
    pub(crate) fn follow_plans<'p>(&mut self, plans: impl Iterator<Item = &'p PlanView> + Clone) {
        let print = LivePlans::print_of(plans.clone());
        if print != self.plans.print() {
            self.plans = Arc::new(LivePlans::of(plans, print));
        }
    }

    /// Blank rows above every block, the first one included, and after the
    /// conversation's end: chat messages are spaced apart and from the
    /// body's edges, the terminal's commands follow each other like a
    /// shell's, flush to its prompt.
    pub(crate) const fn block_gap(&self) -> usize {
        if self.terminal {
            0
        } else {
            crate::design::MESSAGE_GAP_ROWS
        }
    }

    /// Bring the cache up to date with the messages of its pane drawn
    /// `width` columns wide, prose as wide as `measure` makes it. Activity
    /// still in progress is redrawn every frame, with `spinner`. The chat
    /// (not the terminal pane) shows `posts`, the posts of the channel the
    /// agent coordinates, among its messages by time.
    ///
    /// Returns `true` when every block was reflowed because the width or
    /// theme changed, so line positions from the last frame no longer apply.
    pub(crate) fn update(
        &mut self,
        (messages, posts): (&VecDeque<Message>, &[ChannelPostView]),
        (width, measure): (usize, Measure),
        theme: &Theme,
        spinner: &str,
        groups: &GroupState<'_>,
    ) -> bool {
        let started = std::time::Instant::now();
        let reflowed = self.reflow(width, theme);
        let history = self.history(messages);
        let posts: &[ChannelPostView] = if self.terminal { &[] } else { posts };
        let post_messages: Vec<Message> = posts.iter().map(post_message).collect();
        let shown = interleave_posts(history, posts, &post_messages);
        let (runs, places) = self.places(&shown);
        let now = self.now();
        let layout = Layout {
            terminal: self.terminal,
            prompt: &self.prompt,
            width,
            measure,
            theme,
            spinner,
            frame: self.frame,
            codes: &self.codes,
            now,
        };
        self.order.clear();
        let mut senders = senders::Senders::new(&self.names);
        let plans = Arc::clone(&self.plans);
        let groups = (groups, newest_plan_card(&shown), &*plans);
        let mut stale = Vec::new();
        for (i, (run, place)) in runs.iter().zip(&places).enumerate() {
            let members = &shown[run.clone()];
            let heading = senders.next(members).filter(|_| !self.terminal);
            let block = Stale::of((members, heading), *place, groups, i + 1 == runs.len())
                .by(self.author_of(members));
            self.order.push(block.key);
            if !block.live && self.is_current(&block) {
                continue;
            }
            let streams = layout.streams(&block, self.entries.get(&block.key));
            if streams || layout.keeps_steps(&block) {
                let before = self.entries.remove(&block.key);
                let closed = before.as_ref().and_then(BlockLines::closed_code);
                let laid = layout.block(&block, before);
                notes::laid_on(&mut self.notes, streams, closed, &laid);
                self.entries.insert(block.key, laid);
            } else {
                stale.push(block);
            }
        }
        let laid = layout.blocks(&stale);
        notes::laid_afresh(&mut self.notes, &laid, stale.len() >= PARALLEL_BLOCKS);
        self.store(&stale, laid);
        self.refresh_headers(&now);
        self.finish_update(reflowed, started);
        reflowed
    }

    /// Note that code is drawn plain when a block kept as it was drawn
    /// has it so, and what this update did.
    fn finish_update(&mut self, reflowed: bool, started: std::time::Instant) {
        // Blocks kept as they were drawn have code plain all the same.
        if self.entries.values().any(|block| block.plain.is_some()) {
            syntax::drew_plain();
        }
        notes::updated(
            &mut self.notes,
            reflowed,
            self.order.len(),
            started.elapsed(),
        );
    }

    /// The id of the one agent who wrote `members`, when the codes name
    /// it: a file link of theirs looks in its checkout first.
    fn author_of(&self, members: &[&Message]) -> Option<String> {
        let (sender, user) = senders::sender_of(members, &self.names)?;
        (!user).then(|| self.codes.sender_id(&sender).map(str::to_string))?
    }

    /// Make links of `codes` from the next [`Self::update`] on. Blocks
    /// are laid out again only when the codes changed, so a member who
    /// joins later turns into a link where it is named.
    pub(crate) fn set_agent_codes(
        &mut self,
        codes: &std::sync::Arc<crate::app::agent_links::AgentCodes>,
    ) {
        if self.codes.fingerprint() != codes.fingerprint() {
            self.codes = std::sync::Arc::clone(codes);
            self.entries.clear();
        }
    }

    /// Forget every block when the `width` or `theme` changed, returning
    /// whether they did.
    fn reflow(&mut self, width: usize, theme: &Theme) -> bool {
        let reflowed = self.width != width || self.theme.as_ref() != Some(theme);
        if reflowed {
            self.width = width;
            self.theme = Some(theme.clone());
            self.entries.clear();
        }
        reflowed
    }

    /// The messages of `messages` this pane draws, each notice once
    /// ([`timeline::without_echoes`]).
    fn history<'m>(&self, messages: &'m VecDeque<Message>) -> Vec<&'m Message> {
        let history: Vec<&Message> = messages
            .iter()
            .filter(|m| m.shell_run().is_some() == self.terminal && !m.is_empty_reply())
            .collect();
        timeline::without_echoes(&history)
    }

    /// The blocks of `shown`, the runs of its messages each is, and each
    /// one's place in its turn; the terminal pane has no turns.
    fn places<'a>(&self, shown: &[&'a Message]) -> (Vec<Range<usize>>, Vec<TurnPlace<'a>>) {
        let runs = block_runs(shown);
        let places = if self.terminal {
            vec![TurnPlace::alone(); runs.len()]
        } else {
            turn_places(shown, &runs)
        };
        (runs, places)
    }

    /// Whether the lines kept for `block` were drawn from what it is now,
    /// and highlighted as far as they can be.
    fn is_current(&self, block: &Stale<'_>) -> bool {
        self.entries.get(&block.key).is_some_and(|kept| {
            kept.revision == block.revision
                && kept.plain.is_none_or(|since| since == syntax::colored())
        })
    }

    /// Keep the `laid` lines of the `stale` blocks, and forget blocks no
    /// longer shown.
    fn store(&mut self, stale: &[Stale<'_>], laid: Vec<BlockLines>) {
        for (block, lines) in stale.iter().zip(laid) {
            self.entries.insert(block.key, lines);
        }
        if self.entries.len() > self.order.len() {
            let live: HashSet<u64> = self.order.iter().copied().collect();
            self.entries.retain(|id, _| live.contains(id));
        }
    }
}

/// Run `f`, and when it drew code plain while highlighted later, keep in
/// `plain` how much highlighting was done later before it
/// ([`syntax::colored`]), unless it holds an earlier count.
fn noting_plain<R>(plain: &mut Option<u64>, f: impl FnOnce() -> R) -> R {
    let since = syntax::colored();
    let (result, drew) = syntax::noting_plain(f);
    if drew {
        plain.get_or_insert(since);
    }
    result
}

#[cfg(test)]
mod codes_tests;
#[cfg(test)]
mod header_tests;
#[cfg(test)]
mod inbox_fold_tests;
#[cfg(test)]
mod notes_tests;
#[cfg(test)]
mod notice_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod timings;
#[cfg(test)]
mod tool_rows_tests;
