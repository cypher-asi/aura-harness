//! QUEUE's list as drawn on screen: the lines of its rows from the top
//! of the first row on screen, the lines scrolled off it dropped, with
//! where their links went and which lines are a day's heading.

use super::rows::EntryRows;
use super::ScreenLinks;
use ratatui::layout::Rect;
use ratatui::text::Line;
use std::time::Duration;

/// The entries drawn so far into `rows`, the list's content from the top
/// of its first row on screen, whose first `skip` lines are scrolled off:
/// their lines, where their links went on screen, the lines that are a
/// day's heading, and when the soonest time changes.
pub(super) struct Drawn {
    rows: Rect,
    skip: usize,
    lines: Vec<Line<'static>>,
    links: ScreenLinks,
    heads: Vec<usize>,
    due: Option<Duration>,
}

/// What [`Drawn`] shows on screen: its lines, the links on them, which
/// lines are a heading's (from the top of the rows), and the due time.
pub(super) struct Shown {
    pub lines: Vec<Line<'static>>,
    pub links: ScreenLinks,
    pub heads: Vec<u16>,
    pub due: Option<Duration>,
}

impl Drawn {
    pub(super) const fn new(rows: Rect, skip: usize) -> Self {
        Self {
            rows,
            skip,
            lines: Vec::new(),
            links: Vec::new(),
            heads: Vec::new(),
            due: None,
        }
    }

    /// Add `entry`, drawn from line `top` of the content, the skipped
    /// lines included.
    pub(super) fn add(&mut self, top: usize, entry: EntryRows) {
        for link in entry.links {
            let Some(line) = (top + link.line).checked_sub(self.skip) else {
                continue;
            };
            let (Ok(y), Ok(x), Ok(width)) = (
                u16::try_from(line),
                u16::try_from(link.x),
                u16::try_from(link.width),
            ) else {
                continue;
            };
            if y < self.rows.height && width > 0 {
                let area = Rect::new(self.rows.x + x, self.rows.y + y, width, 1);
                self.links.push((link.key, area, link.url));
            }
        }
        if let Some(due) = entry.due {
            self.due = Some(self.due.map_or(due, |soonest| soonest.min(due)));
        }
        self.lines.extend(entry.lines);
    }

    /// Add a day's heading, its title on its first line.
    pub(super) fn add_heading(&mut self, lines: Vec<Line<'static>>) {
        self.heads.push(self.lines.len());
        self.lines.extend(lines);
    }

    /// Add `lines` with no links.
    pub(super) fn add_lines(&mut self, lines: Vec<Line<'static>>) {
        self.lines.extend(lines);
    }

    /// The `visible` lines on screen, past the skipped ones.
    pub(super) fn finish(mut self, visible: usize) -> Shown {
        let skip = self.skip.min(self.lines.len());
        self.lines.drain(..skip);
        self.lines.truncate(visible);
        let heads = (self.heads.iter())
            .filter_map(|head| head.checked_sub(self.skip))
            .filter(|&head| head < visible)
            .filter_map(|head| u16::try_from(head).ok())
            .collect();
        Shown {
            lines: self.lines,
            links: self.links,
            heads,
            due: self.due,
        }
    }
}
