//! Laying chat blocks out, across threads when there are many.

use super::group::{group_lines, group_view, more_toggles, single_lines, KeptSteps};
use super::header::{self, Header};
use super::message::message_lines;
use super::plan_card::{card_lines, LivePlans};
use super::senders::Heading;
use super::stream::{self, Laid, Settled};
use super::turn_records::StepRecords;
use super::{content_lines, noting_plain, BlockLines, GroupState, TurnPlace};
use crate::app::{ImageHit, ToggleRow};
use crate::components::{syntax, Message, MessageRole};
use crate::renderer::activity::{GroupView, Marks};
use crate::renderer::command::shell_lines;
use crate::renderer::images::message_image_lines;
use crate::renderer::segments::{reply_footer, reply_meta};
use crate::renderer::text::Measure;
use crate::view::chat::BlockRole;
use crate::Theme;
use ratatui::text::Line;
use rayon::prelude::*;
use std::hash::{Hash, Hasher};
use std::num::NonZeroUsize;
use std::sync::OnceLock;

/// Blocks to lay out at once from which they are laid out across
/// threads: fewer take less time than handing them out does.
pub(super) const PARALLEL_BLOCKS: usize = 16;

/// Most threads blocks are laid out on.
const MOST_LAYOUT_THREADS: usize = 8;

/// What every block of a frame is laid out with.
#[derive(Clone, Copy)]
pub(super) struct Layout<'a> {
    pub(super) terminal: bool,
    pub(super) prompt: &'a str,
    pub(super) width: usize,
    pub(super) measure: Measure,
    pub(super) theme: &'a Theme,
    pub(super) spinner: &'a str,
    /// The animation frame a plan card being written shimmers at
    pub(super) frame: usize,
    /// Agent codes to make links of, in prose
    pub(super) codes: &'a crate::app::agent_links::AgentCodes,
    /// The time the headers read at
    pub(super) now: chrono::DateTime<chrono::FixedOffset>,
}

/// A block whose lines are out of date.
pub(super) struct Stale<'a> {
    /// The id of its first message
    pub(super) key: u64,
    pub(super) revision: u64,
    pub(super) members: &'a [&'a Message],
    /// The header it opens a group of one author's messages with
    heading: Option<Heading>,
    view: Option<GroupView>,
    pub(super) live: bool,
    place: TurnPlace<'a>,
    /// The records it lists under its thinking steps
    records: StepRecords,
    /// Whether it is open, when it is a plan card
    pub(super) plan_open: Option<bool>,
    /// Its plan's steps as they stand, when it is a plan card of a known
    /// plan (`plan_card::LivePlans`)
    pub(super) plan_steps: Option<&'a [crate::events::TodoView]>,
    /// Who wrote it, by agent id, when one agent did
    author: Option<String>,
}

impl<'a> Stale<'a> {
    /// The block of `members`, at `place` in its turn, and what it is drawn
    /// from; `last` when it is the chat's last block, `newest_plan` the
    /// chat's newest plan card, and `plans` the steps plan cards follow.
    pub(super) fn of(
        (members, heading): (&'a [&'a Message], Option<Heading>),
        place: TurnPlace<'a>,
        (groups, newest_plan, plans): (&GroupState<'_>, Option<u64>, &'a LivePlans),
        last: bool,
    ) -> Self {
        let key = members[0].version().0;
        let is_group = members.len() > 1 && members[0].activity_step().is_some();
        let live = members
            .iter()
            .any(|m| m.is_live_activity() || m.is_live_boot())
            || (is_group && groups.turn_live && last);
        let view = is_group.then(|| group_view(groups.open.get(&key).copied(), groups.expand_all));
        let plan_open = (members.len() == 1 && super::is_plan_card(members[0]))
            .then(|| super::plan_card_open(groups.plans, newest_plan, key));
        let records = StepRecords::of(members, &place, groups);

        let mut hasher = std::hash::DefaultHasher::new();
        for member in members {
            member.version().hash(&mut hasher);
        }
        // A header that comes, goes or changes lays the block out again,
        // as does a plan card folding or opening.
        (view, live, &place, &heading, plan_open, &records).hash(&mut hasher);
        let revision = hasher.finish();
        Self {
            key,
            revision,
            members,
            heading,
            view,
            live,
            place,
            records,
            plan_open,
            plan_steps: None,
            author: None,
        }
        .following(plans)
    }

    /// The block, written by the agent with id `author`, whose file links
    /// look in its checkout ([`super::file_owners`]).
    pub(super) fn by(mut self, author: Option<String>) -> Self {
        let mut hasher = std::hash::DefaultHasher::new();
        (self.revision, &author).hash(&mut hasher);
        self.revision = hasher.finish();
        self.author = author;
        self
    }
}

impl Layout<'_> {
    /// What step and group markers are drawn with: the spinner, and the
    /// front end's own chevrons when it draws icons.
    const fn marks(&self) -> Marks<'_> {
        Marks {
            spinner: self.spinner,
            hosted: self.measure.icons(),
        }
    }

    /// Whether `block` is a reply laid out from how it was the last time,
    /// `before`: one still being written, or one just written that was
    /// laid out as it was.
    pub(super) fn streams(self, block: &Stale<'_>, before: Option<&BlockLines>) -> bool {
        !self.terminal
            && block.view.is_none()
            && block.members.len() == 1
            && (stream::applies(block.members[0])
                || (stream::is_reply(block.members[0])
                    && before.is_some_and(|before| before.settled.is_some())))
    }

    /// Whether `block` is a group of steps, or one step, still running,
    /// laid out from the steps it had the last time.
    pub(super) fn keeps_steps(self, block: &Stale<'_>) -> bool {
        block.live
            && (block.view.is_some()
                || (block.members.len() == 1 && block.members[0].activity_step().is_some()))
    }

    /// The lines of `blocks`, in order. A width or theme change, an agent
    /// switch or a chat's first frame lays out every block, which is
    /// shared out across threads.
    pub(super) fn blocks(self, blocks: &[Stale<'_>]) -> Vec<BlockLines> {
        if blocks.len() >= PARALLEL_BLOCKS {
            if let Some(pool) = layout_threads() {
                let later = syntax::highlights_later();
                return pool.install(|| {
                    blocks
                        .par_iter()
                        .map(|block| {
                            syntax::highlight_later(later);
                            self.block(block, None)
                        })
                        .collect()
                });
            }
        }
        blocks.iter().map(|block| self.block(block, None)).collect()
    }

    /// The lines of `block`. A reply still being written goes on from
    /// `before`, how it was laid out the last time.
    pub(super) fn block(self, block: &Stale<'_>, before: Option<BlockLines>) -> BlockLines {
        let mut plain = None;
        let Body {
            mut laid,
            mut toggles,
            settled,
            steps,
        } = noting_plain(&mut plain, || self.body(block, before));
        let members = block.members;
        let header = self.put_header(block, (&mut laid, &mut toggles));
        let images = self.push_images(members, &mut laid.lines);
        if let Some(reply) = block.place.meta {
            push_footer(&mut laid.lines, reply, self.width, self.theme);
        }
        // A harness notice is the harness's, not the user's, and an inbox
        // message another agent's, open or not.
        let user = !self.terminal
            && members.len() == 1
            && members[0].role() == MessageRole::User
            && members[0].inbox_fold().is_none()
            && members[0].harness_notice().is_none()
            && members[0].sender_origin().is_user();
        if !self.terminal {
            let grid = self.measure.is_grid();
            super::codes::link_agent_codes(&mut laid, self.codes, (self.theme, grid));
            super::file_owners::own_file_links(&mut laid, block.author.as_deref());
        }
        let Laid {
            lines,
            prose,
            codes,
            links,
        } = laid;
        BlockLines {
            revision: revision_of(block, &lines),
            plain,
            user,
            lines,
            toggles,
            images,
            codes,
            links,
            prose,
            settled,
            header,
            steps,
            plan_open: block.plan_open,
            author: block.author.clone(),
        }
    }

    /// Put the header above `block` when it opens a group of one
    /// author's messages, and return it.
    /// Its sender's name links to their agent's chat in the chat, not in
    /// the terminal pane.
    fn put_header(self, block: &Stale<'_>, laid: (&mut Laid, &mut [ToggleRow])) -> Option<Header> {
        let heading = block.heading.clone()?;
        let gap = self.header_gap(block.members);
        let (mut header, line) = Header::new(heading, gap, &self.now, self.theme);
        let (laid, toggles) = laid;
        header::put_header((&header, line), (&mut *laid, toggles));
        if !self.terminal {
            header.link_sender(laid, self.codes);
        }
        Some(header)
    }

    /// Blank rows between a header and `members`: the message gap when
    /// they are drawn as rows (steps, diffs, a boot console), as the doc
    /// draws them ([`BlockRole::Rows`]), none over text, which sits right
    /// under its author's name.
    fn header_gap(self, members: &[&Message]) -> usize {
        let rows = super::doc::role_of(members) == BlockRole::Rows;
        if rows && !self.terminal {
            crate::design::MESSAGE_GAP_ROWS
        } else {
            0
        }
    }

    /// What `block` is drawn as before its author's label, images, footer
    /// and frame.
    fn body(self, block: &Stale<'_>, before: Option<BlockLines>) -> Body {
        let members = block.members;
        if let (1, Some(mut card)) = (members.len(), super::plan_card(members[0])) {
            card.open = block.plan_open.unwrap_or(false);
            card.follow(block.plan_steps.unwrap_or_default());
            let marks = (self.frame, self.measure.icons());
            let card = card_lines((members[0], &card), self.width, self.theme, marks);
            return Body::of(card);
        }
        let shell = members[0].shell_run().filter(|_| self.terminal);
        match (shell, block.view) {
            // A line keeps the prompt it was typed at.
            (Some(run), _) => {
                let prompt = run.prompt.as_deref().unwrap_or(self.prompt);
                let lines = shell_lines(run, prompt, self.width, self.theme);
                Body::of((Laid::of(lines), Vec::new()))
            }
            (None, Some(view)) => self.group_body(block, view, before),
            (None, None) if members.len() > 1 => Body::of(self.run_lines(members)),
            (None, None) if self.streams(block, before.as_ref()) => self.stream_body(block, before),
            (None, None) => self.single_body(block, before),
        }
    }

    /// A group of steps, keeping its steps while it is live.
    fn group_body(self, block: &Stale<'_>, view: GroupView, before: Option<BlockLines>) -> Body {
        // Only a live group is laid out again while it stays the
        // same, so only its steps are worth keeping.
        let kept = block
            .live
            .then(|| before.map(|block| block.steps).unwrap_or_default());
        let (lines, toggles, steps) = group_lines(
            block.members,
            (view, block.live),
            (&block.place, &block.records),
            (self.width, self.theme, self.marks()),
            kept,
        );
        Body {
            laid: Laid::of(lines),
            toggles,
            settled: None,
            steps,
        }
    }

    /// A run of messages sharing a block, such as notices, one after another.
    fn run_lines(self, members: &[&Message]) -> (Laid, Vec<ToggleRow>) {
        let mut laid = Laid::default();
        let mut toggles = Vec::new();
        for member in members {
            let (more, rows) =
                message_lines(member, (self.width, self.measure), self.theme, self.spinner);
            toggles.extend(more_toggles(member, rows, laid.lines.len()));
            laid.add(more);
        }
        (laid, toggles)
    }

    /// A reply being written or just written, going on from how it was
    /// laid out `before`. Once written, it keeps nothing to go on from.
    fn stream_body(self, block: &Stale<'_>, before: Option<BlockLines>) -> Body {
        let Self {
            width,
            measure,
            theme,
            ..
        } = self;
        // Code it settled plain is colored by laying it out afresh, once
        // highlighting done since may have been its.
        let before = before.filter(|block| {
            (block.settled.as_ref().and_then(Settled::plain))
                .is_none_or(|since| since == syntax::colored())
        });
        let (mut laid, mut state) = before.map_or_else(Default::default, |block| {
            let mut laid = Laid {
                lines: block.lines,
                prose: block.prose,
                codes: block.codes,
                links: block.links,
            };
            // The header goes on again once the reply is laid out on.
            if let Some(header) = &block.header {
                laid.pull_up(header.rows());
            }
            (laid, block.settled.unwrap_or_default())
        });
        let reply = block.members[0];
        let render =
            |text: &str| content_lines(text, MessageRole::Assistant, (width, measure), theme);
        state.extend(
            reply.content(),
            &mut laid,
            render,
            ((width, measure.icons()), theme),
        );
        if state.plain().is_some() {
            syntax::drew_plain();
        }
        Body {
            laid,
            toggles: Vec::new(),
            settled: reply.is_streaming().then_some(state),
            steps: KeptSteps::new(),
        }
    }

    /// A block of one message.
    fn single_body(self, block: &Stale<'_>, before: Option<BlockLines>) -> Body {
        let members = block.members;
        // A lone step that runs is drawn again every frame; one
        // that is done is cached whole, so keeps nothing.
        let mut kept = (block.live && members[0].activity_step().is_some())
            .then(|| before.map(|block| block.steps).unwrap_or_default());
        let (laid, toggles) = single_lines(
            members[0],
            (&block.place, &block.records),
            (self.width, self.measure),
            self.theme,
            self.spinner,
            kept.as_mut(),
        );
        Body {
            laid,
            toggles,
            settled: None,
            steps: kept.unwrap_or_default(),
        }
    }

    /// The image thumbnails of a lone message, after its `lines`.
    fn push_images(self, members: &[&Message], lines: &mut Vec<Line<'static>>) -> Vec<ImageHit> {
        let mut images = Vec::new();
        if !self.terminal && members.len() == 1 && !members[0].images().is_empty() {
            let (more, hits) = message_image_lines(members[0], self.width, self.theme);
            let start = lines.len();
            images.extend(hits.into_iter().map(|hit| ImageHit {
                line: start + hit.line,
                ..hit
            }));
            lines.extend(more);
        }
        if !self.terminal && members.len() == 1 {
            lines.extend(super::super::images::message_file_lines(
                members[0], self.theme,
            ));
        }
        images
    }
}

/// A block's lines before its author's label, images, footer and frame,
/// its rows that toggle, how much of a streaming reply is settled, and
/// what a live block keeps of its steps.
struct Body {
    laid: Laid,
    toggles: Vec<ToggleRow>,
    settled: Option<Settled>,
    steps: KeptSteps,
}

impl Body {
    /// A body that settles and keeps nothing.
    fn of((laid, toggles): (Laid, Vec<ToggleRow>)) -> Self {
        Self {
            laid,
            toggles,
            settled: None,
            steps: KeptSteps::new(),
        }
    }
}

/// The revision of `block` laid out as `lines`. A live block's clocks
/// move with no message changing, so its revision covers its lines too,
/// or the doc and the desktop would keep showing it as it first was. A
/// settled block's stays what it was drawn from, which is what the line
/// cache checks to keep it.
fn revision_of(block: &Stale<'_>, lines: &[Line<'static>]) -> u64 {
    if !block.live {
        return block.revision;
    }
    let mut hasher = std::hash::DefaultHasher::new();
    (block.revision, lines).hash(&mut hasher);
    hasher.finish()
}

/// The threads chat blocks are laid out on, or `None` with one core.
/// They start with the first chat long enough to need them, from the
/// thread that draws the UI, so they run at its priority and not the
/// agents'.
fn layout_threads() -> Option<&'static rayon::ThreadPool> {
    static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
    POOL.get_or_init(|| {
        let threads = std::thread::available_parallelism()
            .map_or(1, NonZeroUsize::get)
            .min(MOST_LAYOUT_THREADS);
        if threads < 2 {
            return None;
        }
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|index| format!("aura-layout-{index}"))
            .build()
            .map_err(|error| tracing::warn!(%error, "laying chats out on one thread"))
            .ok()
    })
    .as_ref()
}

/// The footer of `reply`, a turn's latest, under the `lines` of the
/// turn's last block from the agent: the model, tokens, cost and who paid
/// for them, on one line.
fn push_footer(lines: &mut Vec<Line<'static>>, reply: &Message, width: usize, theme: &Theme) {
    let meta = reply_meta(reply.model(), reply.usage(), reply.sources());
    let Some(footer) = reply_footer(&meta, width, theme) else {
        return;
    };
    // Separate the closing meta line from the reply body (or the
    // activity lines above it) with a blank row so it reads as a
    // distinct footer rather than another content line.
    let separated = lines
        .last()
        .is_none_or(|line| line.spans.iter().all(|s| s.content.trim().is_empty()));
    if !separated {
        lines.push(Line::from(""));
    }
    lines.push(footer);
}
