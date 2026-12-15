//! The line that heads a group of messages from one author in the chat:
//! the author's name in the chat's text color, then when the group's
//! first message was sent in the secondary color, `RUS384 12:58 PM`
//! (see [`super::senders`]). The time is a clock time, dated once the
//! day is over: the line is kept with the block, and only that line is
//! drawn again when its time reads differently, never the message under
//! it.
//!
//! Text starts on the row under the line. A block that opens on tool rows
//! (steps, a diff, a boot console) starts [`MESSAGE_GAP_ROWS`] lower, as
//! far from the name as it would sit from text above it, so the rows are
//! set off like a paragraph wherever they fall in a message.
//!
//! [`MESSAGE_GAP_ROWS`]: crate::design::MESSAGE_GAP_ROWS

use super::senders::Heading;
use super::stream::Laid;
use super::ChatLineCache;
use crate::app::agent_links::{agent_link_url, AgentCodes};
use crate::app::{LinkHit, ToggleRow};
use crate::components::{clock_time, clock_time_changes};
use crate::renderer::text::display_width;
use crate::Theme;
use aura_ui::avatar::Avatar;
use chrono::{DateTime, FixedOffset, Utc};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::ops::Range;
use std::time::Duration;

/// The header a block was drawn with: its line is the block's first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Header {
    /// Who sent the message, whether it is the user, and when
    heading: Heading,
    /// The sender's avatar, worked out once with the header
    avatar: Avatar,
    /// When the line's time next reads differently, in Unix milliseconds;
    /// `None` when it won't
    changes_at_ms: Option<u64>,
    /// The number of the link the sender's name is, opening their agent's
    /// chat, when the app can open that agent
    link: Option<usize>,
    /// Blank rows under the line, before the block's own: the chat's
    /// message gap when the block opens on tool rows, none over text
    gap: usize,
}

impl Header {
    /// The header of `heading`, `gap` blank rows over the block's own, and
    /// its line as read at `now`.
    pub(super) fn new(
        heading: Heading,
        gap: usize,
        now: &DateTime<FixedOffset>,
        theme: &Theme,
    ) -> (Self, Line<'static>) {
        let avatar = Avatar::of(&heading.sender, heading.user);
        let mut header = Self {
            heading,
            avatar,
            changes_at_ms: None,
            link: None,
            gap,
        };
        let line = header.read_at(now, theme);
        (header, line)
    }

    /// Rows the header takes over the block's own: its line and its gap.
    pub(crate) const fn rows(&self) -> usize {
        1 + self.gap
    }

    /// The line as read at `now`, noting when it next reads differently.
    fn read_at(&mut self, now: &DateTime<FixedOffset>, theme: &Theme) -> Line<'static> {
        let at = (self.heading.at_ms)
            .and_then(|ms| i64::try_from(ms).ok())
            .and_then(DateTime::<Utc>::from_timestamp_millis)
            .map(|at| at.with_timezone(&now.timezone()));
        self.changes_at_ms = at.as_ref().and_then(|at| {
            let left = clock_time_changes(at, now)?;
            let left = u64::try_from(left.as_millis()).ok()?;
            unix_ms(now).checked_add(left)
        });
        let when = at.map(|at| clock_time(&at, now));
        header_line(&self.heading.sender, when.as_deref(), theme)
    }

    /// Who sent the message, whether it is the user, and when.
    pub(crate) const fn heading(&self) -> &Heading {
        &self.heading
    }

    /// The sender's avatar.
    pub(crate) const fn avatar(&self) -> &Avatar {
        &self.avatar
    }

    /// Make the sender's name on the header's line, `laid`'s first, a
    /// link to their agent's chat when `codes` names one agent by it.
    /// The user's name is never one.
    pub(super) fn link_sender(&mut self, laid: &mut Laid, codes: &AgentCodes) {
        let id = (!self.heading.user)
            .then(|| codes.sender_id(&self.heading.sender))
            .flatten();
        let Some(id) = id else {
            return;
        };
        let link = LinkHit::numbers(&laid.links);
        laid.links.push(LinkHit {
            line: 0,
            x: 0,
            width: u16::try_from(display_width(&self.heading.sender)).unwrap_or(u16::MAX),
            link,
            url: agent_link_url(id),
        });
        self.link = Some(link);
    }

    /// Whether the line's time reads differently by `now_ms`.
    fn is_due(&self, now_ms: u64) -> bool {
        self.changes_at_ms.is_some_and(|due| now_ms >= due)
    }
}

/// `RUS384 12:58 PM`: the author in the chat's `text`, the time a blank
/// after it in `secondary`, both at regular weight (nothing is bold).
pub(super) fn header_line(sender: &str, when: Option<&str>, theme: &Theme) -> Line<'static> {
    let mut spans = vec![Span::styled(
        sender.to_string(),
        Style::default().fg(theme.colors.text),
    )];
    if let Some(when) = when {
        let secondary = Style::default().fg(theme.colors.secondary);
        spans.push(Span::styled(format!(" {when}"), secondary));
    }
    Line::from(spans)
}

/// Put `header`'s `line` above the block's lines, its gap of blank rows
/// between them, moving the rows of its toggles, copy buttons, links and
/// prose down to match.
pub(super) fn put_header(
    (header, line): (&Header, Line<'static>),
    (laid, toggles): (&mut Laid, &mut [ToggleRow]),
) {
    let rows = header.rows();
    let head = std::iter::once(line).chain(std::iter::repeat_n(Line::default(), header.gap));
    laid.lines.splice(0..0, head);
    laid.push_down(rows);
    for toggle in toggles {
        toggle.line += rows;
    }
}

/// `now` in Unix milliseconds; 0 before 1970.
fn unix_ms(now: &DateTime<FixedOffset>) -> u64 {
    u64::try_from(now.timestamp_millis()).unwrap_or(0)
}

impl super::BlockLines {
    /// The link the sender's name on the block's header is, when it opens
    /// a group and names an agent the app can open; the avatar beside it
    /// opens the same chat.
    pub(crate) fn sender_link(&self) -> Option<&LinkHit> {
        let link = self.header.as_ref()?.link?;
        self.links
            .iter()
            .find(|hit| hit.link == link && hit.line == 0)
    }
}

impl ChatLineCache {
    /// Name the chat's agent and the user in headers from the next
    /// [`Self::update`] on. Blocks are laid out again only when either
    /// name changed.
    pub(crate) fn set_names(&mut self, names: super::senders::Names) {
        if self.names != names {
            self.names = names;
            self.entries.clear();
        }
    }

    /// Read the headers at `now` from the next [`Self::update`] on,
    /// rather than at the clock's time.
    #[cfg(test)]
    pub(crate) fn set_clock(&mut self, now: DateTime<FixedOffset>) {
        self.clock = Some(now);
    }

    /// The time the headers are read at.
    pub(super) fn now(&self) -> DateTime<FixedOffset> {
        self.clock
            .unwrap_or_else(|| chrono::Local::now().fixed_offset())
    }

    /// Draw again, at `now`, the header lines whose time reads
    /// differently by then. Only those lines change; a block's other
    /// lines stay as they were laid out.
    pub(super) fn refresh_headers(&mut self, now: &DateTime<FixedOffset>) {
        let Some(theme) = self.theme.clone() else {
            return;
        };
        let now_ms = unix_ms(now);
        for block in self.entries.values_mut() {
            let Some(header) = block.header.as_mut().filter(|h| h.is_due(now_ms)) else {
                continue;
            };
            let line = header.read_at(now, &theme);
            if let Some(first) = block.lines.first_mut() {
                *first = line;
            }
        }
    }

    /// How long until a header shown on `rows` (counted from the chat's
    /// first row, as of the last [`Self::update`]) reads differently, so
    /// the screen is drawn again then. `None` when none on them will.
    pub(crate) fn time_due(&self, rows: &Range<usize>) -> Option<Duration> {
        let gap = self.block_gap();
        let mut row = 0;
        let mut due: Option<u64> = None;
        for block in self.blocks() {
            row += gap;
            let soonest = block.header.as_ref().and_then(|h| h.changes_at_ms);
            if let Some(at) = soonest.filter(|_| rows.contains(&row)) {
                due = Some(due.map_or(at, |before| before.min(at)));
            }
            row += block.lines.len();
        }
        let now_ms = unix_ms(&self.now());
        due.map(|at| Duration::from_millis(at.saturating_sub(now_ms)))
    }
}
