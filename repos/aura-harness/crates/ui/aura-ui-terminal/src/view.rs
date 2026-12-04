//! What a side panel shows, for a front end that draws the panels itself.
//!
//! A list tab builds a [`ListView`] of the rows on screen as it renders:
//! what each item is and how it stands, not cells. A tab that describes
//! one thing (POLICIES, HOST, a channel's INFO) keeps its info document
//! as what it was asked to show ([`DocView`]). The terminal draws a view
//! through the widgets ([`ListView::lines`], [`InfoDoc::lines`]). A
//! front end that hosts the panels
//! ([`App::set_host_panels`](crate::App::set_host_panels)) gets the same
//! views ([`App::pane_views`](crate::App::pane_views)) and draws them
//! itself, so the two front ends show one panel. Until it sets them out
//! its own way, [`PaneView::draw`] gives it the rows as the terminal draws
//! them.
//!
//! The terminal UI still lays a hosted panel out in the grid, so clicks,
//! the wheel and text selection keep working on its cells.

use crate::app::{clear_terminal_marks, content_runs_in};
use crate::components::{
    mark_drop, CellState, DropLine, HeadingGap, InfoDoc, ListHeading, SearchField,
};
use crate::events::RecordStatus;
use crate::renderer::{empty_line, pad_sides, record_line};
use crate::{ContentRun, FoldRow, PaneTab, Theme};
use aura_ui::icon::Icon;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Widget};

pub mod chat;
mod item;
mod mail;
pub use item::{ItemBadge, ItemButton, ItemCloud, ListItem, RowEnd, SecondRow};
pub use mail::MailRow;

/// One side panel's body as it is on screen this frame.
#[derive(Debug, Clone, PartialEq)]
pub struct PaneView {
    /// The tab showing
    pub tab: PaneTab,
    /// The panel's body, its borders included, below its title bar
    pub panel: Rect,
    /// Where the body's rows are: inside the borders, below the blank row
    /// on top, for a list cut to the rows that fit at the list pitch; a
    /// list's search row ([`ListView::search`]) is the first of them
    pub rows: Rect,
    /// The panel's bottom row, under the rows, when the list pins an item
    /// there ([`ListView::pinned`])
    pub pinned: Option<Rect>,
    pub body: BodyView,
}

/// What a side panel's body shows.
#[derive(Debug, Clone, PartialEq)]
pub enum BodyView {
    /// Things to pick from, a row each
    List(Box<ListView>),
    /// One thing described, line after line
    Document(DocView),
}

/// An info document on screen from line `first` on, inside the side
/// padding of its body's rows.
#[derive(Debug, Clone, PartialEq)]
pub struct DocView {
    /// The document, as its tab built it for the padded rows' width
    pub doc: InfoDoc,
    /// The index of the first line on screen
    pub first: usize,
}

impl PaneView {
    /// The body's rows as the terminal draws them, in a buffer `width`
    /// columns wide, the grid's, and as tall as the rows: the body's row
    /// `k` is the buffer's row `k`, its columns where the grid has them.
    /// Its words in the content face come out of the cells as runs on
    /// those rows.
    #[must_use]
    pub fn draw(&self, width: u16, theme: &Theme) -> (Buffer, Vec<ContentRun>) {
        let mut buffer = Buffer::empty(Rect::new(0, 0, width, self.rows.height));
        let rows = Rect { y: 0, ..self.rows }.intersection(buffer.area);
        match &self.body {
            BodyView::List(list) => {
                draw_lines(&mut buffer, rows, &list.lines(self.rows.width, theme));
            }
            BodyView::Document(doc) => {
                let text = pad_sides(rows);
                Paragraph::new(doc.lines(text, theme)).render(text, &mut buffer);
            }
        }
        let runs = content_runs_in(&mut buffer);
        clear_terminal_marks(&mut buffer);
        (buffer, runs)
    }

    /// The list the panel shows, unless it shows a document.
    #[must_use]
    pub fn list(&self) -> Option<&ListView> {
        match &self.body {
            BodyView::List(list) => Some(list),
            BodyView::Document(_) => None,
        }
    }

    /// The document the panel shows, unless it shows a list.
    #[must_use]
    pub const fn document(&self) -> Option<&DocView> {
        match &self.body {
            BodyView::Document(doc) => Some(doc),
            BodyView::List(_) => None,
        }
    }
}

/// Draw `lines` into `area` of `buf` from its top, one a row, cut to its
/// width, as a `Paragraph` with no wrapping draws them, without laying
/// them out first: lists draw every row on every frame while agents
/// work. A line aligned other than left is drawn as a paragraph does.
pub(crate) fn draw_lines(buf: &mut ratatui::buffer::Buffer, area: Rect, lines: &[Line<'_>]) {
    let area = area.intersection(buf.area);
    for (line, y) in lines.iter().zip(area.top()..area.bottom()) {
        let row = Rect::new(area.x, y, area.width, 1);
        match line.alignment {
            None | Some(ratatui::layout::Alignment::Left) => {
                buf.set_line(area.x, y, line, area.width);
            }
            Some(_) => Paragraph::new(line.clone()).render(row, buf),
        }
    }
}

impl DocView {
    /// The document's lines that fit in `text`, the padded rows, from
    /// [`Self::first`] on.
    #[must_use]
    pub fn lines(&self, text: Rect, theme: &Theme) -> Vec<Line<'static>> {
        let lines = self.doc.lines(usize::from(text.width), theme);
        let shown = lines.into_iter().skip(self.first);
        shown.take(usize::from(text.height)).collect()
    }
}

/// A list's rows on screen, from `first` on.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ListView {
    pub rows: Vec<ListRow>,
    /// The index of the first row on screen
    pub first: usize,
    /// Rows in the whole list
    pub total: usize,
    /// What the list says on its first row while it has nothing to list
    pub empty: Option<String>,
    /// A muted line a blank row under the rows, saying what the list
    /// waits for
    pub note: Option<String>,
    /// The item on the panel's bottom row, under the list however it
    /// scrolls, such as INTEGRATIONS' "› Vault"
    pub pinned: Option<ListItem>,
    /// Where a dragged item would land, by the list's row indexes
    pub drop: Option<DropLine>,
    /// The search row on the list's first line, over its rows, holding
    /// the list's `+` when it makes something new
    pub search: Option<SearchField>,
}

/// One row of a list. An item carries the row's guides, buttons and
/// second line, so it is far larger than a heading or a blank row, and
/// a list holds only the rows on screen.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum ListRow {
    Item(ListItem),
    /// A header over the items under it, as ARCHIVE heads each day and
    /// MEMBERS heads ACTIVE and ARCHIVED: the one list heading
    /// ([`ListHeading`]), with its blank row when it has one
    Heading(ListHeading),
    /// A kernel record, in KERNEL's columns
    Record(RecordRow),
    /// A blank row, as PROJECTS leaves between one project and the next.
    Blank,
    /// A thread or a message of INBOX.
    Mail(MailRow),
    /// Rows already laid out, as QUEUE's entries are, each the lines the
    /// terminal draws for that row.
    Lines(Vec<Line<'static>>),
}

/// A kernel record as KERNEL lists it: its number, status and kind, what
/// it is about and its group when it has those columns, then the rest of
/// what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordRow {
    /// Selected while the record is shown over the chat
    pub state: CellState,
    pub seq: u64,
    pub status: RecordStatus,
    /// Its transaction's kind, such as `ToolCall`
    pub kind: String,
    /// What it is about and its group, such as a tool and the tool's
    /// group, for a record with those columns
    pub what: Option<(String, String)>,
    /// The rest of what it says, after the columns
    pub detail: String,
}

impl ListRow {
    /// The item on the row, unless it is a heading, a record or a blank
    /// row.
    #[must_use]
    pub const fn item(&self) -> Option<&ListItem> {
        match self {
            Self::Item(item) => Some(item),
            Self::Heading(_) | Self::Record(_) | Self::Blank | Self::Mail(_) | Self::Lines(_) => {
                None
            }
        }
    }

    /// The row's lines `width` columns wide. An item with a row under its
    /// name, and a heading with a blank row, take two.
    #[must_use]
    pub fn lines(&self, width: usize, theme: &Theme) -> Vec<Line<'static>> {
        match self {
            Self::Item(item) => item.lines(width, theme),
            Self::Heading(heading) => heading.lines(width, theme),
            Self::Blank => vec![Line::default()],
            Self::Mail(row) => vec![row.line(width, theme)],
            Self::Lines(lines) => lines.clone(),
            Self::Record(_) => vec![self.line(width, theme)],
        }
    }

    /// How many lines the row takes ([`Self::lines`]), without drawing
    /// them.
    #[must_use]
    pub fn height(&self) -> usize {
        match self {
            Self::Item(item) => item.height(),
            Self::Heading(heading) => heading_rows(heading),
            Self::Lines(lines) => lines.len(),
            Self::Blank | Self::Mail(_) | Self::Record(_) => 1,
        }
    }

    /// The row's first line `width` columns wide; a heading with its blank
    /// row above starts with that blank.
    #[must_use]
    pub fn line(&self, width: usize, theme: &Theme) -> Line<'static> {
        match self {
            Self::Item(item) => item.line(width, theme),
            Self::Record(record) => record_line(record, width, theme),
            Self::Heading(heading) => heading
                .lines(width, theme)
                .into_iter()
                .next()
                .unwrap_or_default(),
            Self::Blank => Line::default(),
            Self::Mail(row) => row.line(width, theme),
            Self::Lines(lines) => lines.first().cloned().unwrap_or_default(),
        }
    }
}

impl ListView {
    /// The same list with its headings' chevrons and its items' buttons
    /// drawn by the front end when `icons` (`App::host_icons`): every row
    /// takes the cells it takes in a terminal, holding the icons' private-use
    /// characters instead of their glyphs.
    #[must_use]
    pub fn with_icons(mut self, icons: bool) -> Self {
        for row in &mut self.rows {
            match row {
                ListRow::Item(item) => item.icons = icons,
                ListRow::Heading(heading) => heading.icons = icons,
                ListRow::Record(_) | ListRow::Blank | ListRow::Mail(_) | ListRow::Lines(_) => {}
            }
        }
        if let Some(pinned) = &mut self.pinned {
            pinned.icons = icons;
        }
        if let Some(search) = &mut self.search {
            search.icons = icons;
        }
        self
    }

    /// The list's lines `width` columns wide: its search row when it has
    /// one, then its rows' ([`Self::row_lines`]).
    #[must_use]
    pub fn lines(&self, width: u16, theme: &Theme) -> Vec<Line<'static>> {
        let Some(search) = &self.search else {
            return self.row_lines(width, theme);
        };
        let mut lines = vec![search.line(usize::from(width), theme)];
        lines.extend(self.row_lines(width, theme));
        lines
    }

    /// What the list says on its first row with nothing to list: "No
    /// matches." while its search filters it, else its own words.
    fn empty_text(&self) -> Option<&str> {
        let searching = self
            .search
            .as_ref()
            .is_some_and(|search| !search.query.trim().is_empty());
        if searching {
            return Some(NO_MATCHES);
        }
        self.empty.as_deref()
    }

    /// The list's rows `width` columns wide: a row's lines each, the edge
    /// a dragged item would land on underlined in the accent on its last
    /// line, then the note. With nothing to list, the line saying so.
    #[must_use]
    pub fn row_lines(&self, width: u16, theme: &Theme) -> Vec<Line<'static>> {
        if let (true, Some(empty)) = (self.rows.is_empty(), self.empty_text()) {
            return vec![empty_line(empty, width, theme)];
        }
        let columns = usize::from(width);
        let mut lines = Vec::new();
        for (row, index) in self.rows.iter().zip(self.first..) {
            let mut row_lines = row.lines(columns, theme);
            if let Some(last) = row_lines.last_mut() {
                mark_drop(last, self.drop, index, columns, theme.colors.success);
            }
            lines.extend(row_lines);
        }
        if let Some(note) = &self.note {
            lines.push(Line::from(""));
            lines.push(empty_line(note, width, theme));
        }
        lines
    }

    /// The lines of the first `height` that hold a heading's title, from
    /// the top of the rows on screen: a front end draws them a single-line
    /// row tall whatever the items' lines are ([`crate::ListBand::heads`]).
    /// The search row, when the list has one, is line 0, drawn as a
    /// heading is.
    #[must_use]
    pub fn heading_lines(&self, height: usize) -> Vec<u16> {
        let lead = usize::from(self.search.is_some());
        let mut heads: Vec<u16> = (lead > 0 && height > 0).then_some(0).into_iter().collect();
        if self.rows.is_empty() {
            return heads;
        }
        let mut line = lead;
        for row in &self.rows {
            if line >= height {
                break;
            }
            if let ListRow::Heading(heading) = row {
                let title = line + usize::from(heading.gap == HeadingGap::Above);
                if let Ok(title) = u16::try_from(title) {
                    if usize::from(title) < height {
                        heads.push(title);
                    }
                }
            }
            line += row.height();
        }
        heads
    }

    /// The collapsible rows among the first `height` lines, from the top
    /// of the rows on screen: each foldable heading at its title's line,
    /// each item whose icon is the fold chevron, each heading item (a
    /// project over its agents) and each item with a fold arrow after its
    /// name (a benchmark), with what it reads and whether it is open. A
    /// front end animates these opening and closing
    /// ([`crate::FoldControl`]).
    #[must_use]
    pub fn fold_rows(&self, height: usize) -> Vec<FoldRow> {
        let mut folds = Vec::new();
        let mut line = 0;
        for row in &self.rows {
            if line >= height {
                break;
            }
            let fold = match row {
                ListRow::Heading(heading) => heading.fold.map(|open| {
                    let title = line + usize::from(heading.gap == HeadingGap::Above);
                    (title, heading.label.clone(), open)
                }),
                ListRow::Item(item) => item_fold(item).map(|open| (line, item.name.clone(), open)),
                ListRow::Record(_) | ListRow::Blank | ListRow::Mail(_) | ListRow::Lines(_) => None,
            };
            if let Some((at, label, open)) = fold.filter(|(at, ..)| *at < height) {
                // A heading's title is one line; an item is clicked on any
                // of its lines.
                let lines = match row {
                    ListRow::Item(_) => row.height(),
                    _ => 1,
                };
                if let (Ok(line), Ok(lines)) = (u16::try_from(at), u16::try_from(lines)) {
                    folds.push(FoldRow {
                        line,
                        label,
                        open,
                        lines,
                    });
                }
            }
            line += row.height();
        }
        folds
    }

    /// The pinned item as a row `width` columns wide.
    #[must_use]
    pub fn pinned_line(&self, width: u16, theme: &Theme) -> Option<Line<'static>> {
        let item = self.pinned.as_ref()?;
        Some(item.line(usize::from(width), theme))
    }
}

/// Whether `item` folds what hangs under it, and then whether it is
/// open: by its fold chevron, the shared one or the same icon padded to
/// the icon column, as PROJECTS' and ARCHIVE's agents draw it; as a heading item, open under the open folder and folded
/// under anything else (the folder, or the spinner of agents at work
/// under it); or by the `▸`/`▾` arrow after its name.
fn item_fold(item: &ListItem) -> Option<bool> {
    let glyph = item.icon.glyph().trim_end();
    let is = |icon: Icon| glyph == icon.glyph(true) || glyph == icon.glyph(false);
    if is(Icon::FoldOpen) || is(Icon::FoldClosed) {
        return Some(is(Icon::FoldOpen));
    }
    if item.heading {
        return Some(is(Icon::FolderOpen));
    }
    match item.badge.as_ref().map(|badge| badge.text.trim()) {
        Some("▾") => Some(true),
        Some("▸") => Some(false),
        _ => None,
    }
}

/// What a list says while its search matches nothing.
pub const NO_MATCHES: &str = "No matches.";

/// Lines a heading takes: its title, and its blank row when it has one.
fn heading_rows(heading: &ListHeading) -> usize {
    1 + usize::from(heading.gap != HeadingGap::None)
}

#[cfg(test)]
mod tests;
