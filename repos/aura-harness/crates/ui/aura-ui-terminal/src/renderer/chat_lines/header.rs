//! The line over a message from an agent in a channel's chat: who sent
//! it and when, as `@ CO1 · 3m ago`. The time reads relative while it is
//! recent and moves on by itself: the line is kept with the block, and
//! only that line is drawn again when its time reads differently, never
//! the message under it.

use super::stream::{is_reply, Laid};
use super::ChatLineCache;
use crate::app::ToggleRow;
use crate::components::{short_relative_time, short_relative_time_changes, Message, MessageRole};
use crate::Theme;
use chrono::{DateTime, FixedOffset, Utc};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::ops::Range;
use std::time::Duration;

/// The header a block was drawn with: its line is the block's first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Header {
    /// Who sent the message, as the line names them
    sender: String,
    /// When it was sent
    at: DateTime<Utc>,
    /// When the line's time next reads differently, in Unix milliseconds;
    /// `None` when that can't be told
    changes_at_ms: Option<u64>,
}

impl Header {
    /// The header of a message `sender` sent `at`, and its line as read
    /// at `now`.
    pub(super) fn new(
        sender: String,
        at: DateTime<Utc>,
        now: &DateTime<FixedOffset>,
        theme: &Theme,
    ) -> (Self, Line<'static>) {
        let mut header = Self {
            sender,
            at,
            changes_at_ms: None,
        };
        let line = header.read_at(now, theme);
        (header, line)
    }

    /// The line as read at `now`, noting when it next reads differently.
    fn read_at(&mut self, now: &DateTime<FixedOffset>, theme: &Theme) -> Line<'static> {
        let at = self.at.with_timezone(&now.timezone());
        self.changes_at_ms = short_relative_time_changes(&at, now).and_then(|left| {
            let left = u64::try_from(left.as_millis()).ok()?;
            unix_ms(now).checked_add(left)
        });
        header_line(&self.sender, &short_relative_time(&at, now), theme)
    }

    /// Who sent the message, and when in Unix milliseconds.
    pub(super) fn source(&self) -> (String, Option<u64>) {
        let at = u64::try_from(self.at.timestamp_millis()).ok();
        (self.sender.clone(), at)
    }

    /// Whether the line's time reads differently by `now_ms`.
    fn is_due(&self, now_ms: u64) -> bool {
        self.changes_at_ms.is_some_and(|due| now_ms >= due)
    }
}

/// `@ CO1 · 3m ago`: the whole line in the theme's secondary text color
/// and the same weight, so it names the message without competing with
/// it. A bold sender drew heavier, and so brighter, than the rest.
pub(super) fn header_line(sender: &str, when: &str, theme: &Theme) -> Line<'static> {
    let secondary = Style::default().fg(theme.colors.secondary);
    Line::from(vec![
        Span::styled("@ ", secondary),
        Span::styled(sender.to_string(), secondary),
        Span::styled(format!(" · {when}"), secondary),
    ])
}

/// Who the block of `members` is from, when it gets a header: an agent's
/// post names its author, and a text reply of the conversation, in the
/// chat of a channel's coordinator, names `coordinator`. The user's
/// messages and posts, the agent's steps, notices and boot consoles get
/// none.
pub(super) fn sender_of(members: &[&Message], coordinator: Option<&str>) -> Option<String> {
    let [message] = members else {
        return None;
    };
    if let Some(author) = message.author() {
        return (message.role() == MessageRole::Assistant).then(|| author.to_string());
    }
    let reply = is_reply(message) && message.boot_console().is_none();
    coordinator.filter(|_| reply).map(str::to_string)
}

/// Put `line`, a header, above the block's lines, moving the rows of its
/// toggles, copy buttons, links and prose down to match.
pub(super) fn put_header(line: Line<'static>, (laid, toggles): (&mut Laid, &mut [ToggleRow])) {
    laid.lines.insert(0, line);
    laid.push_down(1);
    for toggle in toggles {
        toggle.line += 1;
    }
}

/// Put a post's `author` label above its lines, as the user's posts are
/// labelled `You`.
pub(super) fn put_author_label(
    author: &str,
    (laid, toggles): (&mut Laid, &mut [ToggleRow]),
    theme: &Theme,
) {
    let style = Style::default().fg(theme.colors.text);
    put_header(
        Line::from(Span::styled(author.to_string(), style)),
        (laid, toggles),
    );
}

/// `now` in Unix milliseconds; 0 before 1970.
fn unix_ms(now: &DateTime<FixedOffset>) -> u64 {
    u64::try_from(now.timestamp_millis()).unwrap_or(0)
}

impl ChatLineCache {
    /// Head the coordinator's replies with `sender` from the next
    /// [`Self::update`] on, or none with `None`. Blocks are laid out
    /// again only when it changed.
    pub(crate) fn set_sender(&mut self, sender: Option<&str>) {
        if self.sender.as_deref() != sender {
            self.sender = sender.map(str::to_string);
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
        for (i, block) in self.blocks().enumerate() {
            if i > 0 {
                row += gap;
            }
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
