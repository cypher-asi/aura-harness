//! An info body: a read-only document of titled sections of facts. Every
//! panel that describes one thing draws it this way (POLICIES, HOST, a
//! channel's INFO, the RECORD and PROCESS views, a project's info box);
//! panels that list things draw [`super::list_row`] rows instead.
//!
//! ```text
//! boxd · aura-re36-3f9c              title     text
//! ● ready · up 2h 14m                status    the accent
//!
//! RESOURCES  1 near full             section   text, then a muted note
//!   Region    fra                    fact      muted label, value cut with …
//!   Disk      █████████░ 91%         bar       the accent, the rest faint
//!   ✓ read_file   on   per tool      marked    only the glyph colored
//!   `cargo test` commands            item      text, then a muted detail
//!
//! [p] pull changes  [s] sleep        actions   primary keys, muted labels
//! ```
//!
//! A value is [`Value::Plain`] unless it needs attention ([`Value::Flag`],
//! the accent), is an id, a hash or `none` ([`Value::Quiet`]), or says
//! what failed ([`Value::Error`]). Nothing else is colored: section titles
//! never take the accent.
//!
//! Its words (title, sections, plain values) are the chat's `text` in a
//! view over the chat or a dialog, and a step under it, `list_primary`,
//! in a side panel ([`Info::side_panel`]).
//!
//! It keeps what it was asked to show as well as its lines
//! ([`Info::into_doc`]), for a front end that sets documents out itself.

mod doc;
mod layout;
mod text;

pub use doc::{ButtonSpot, InfoBlock, InfoDoc};
pub use text::truncate_line;
pub(crate) use text::wrap;

use super::StatusDot;
use crate::themes::Theme;
use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};
use unicode_width::UnicodeWidthStr;

/// Columns of a fact's label, unless [`Info::label_width`] sets others.
const LABEL_WIDTH: usize = 10;
/// Cells of a use bar.
const BAR_WIDTH: usize = 10;
/// What a section's facts, items and prose are indented by.
const INDENT: &str = "  ";
/// The fewest columns an item's detail is drawn in; fewer drop it.
const MIN_DETAIL: usize = 4;
/// Between two buttons on a line, past the padding each has.
const BUTTON_GAP: &str = " ";

/// How a fact's value is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    /// The document's gray (`text`, or `list_primary` in a side panel):
    /// most values.
    Plain,
    /// `muted`: ids, hashes and `none`.
    Quiet,
    /// The accent: a value that needs attention, as `yolo` or a full disk.
    Flag,
    /// `error`: what failed.
    Error,
}

impl Value {
    /// [`Self::Flag`] when `flag`, else [`Self::Plain`].
    pub const fn flag_if(flag: bool) -> Self {
        if flag {
            Self::Flag
        } else {
            Self::Plain
        }
    }

    fn style(self, theme: &Theme, plain: Color) -> Style {
        Style::default().fg(match self {
            Self::Plain => plain,
            Self::Quiet => theme.colors.muted,
            Self::Flag => theme.colors.success,
            Self::Error => theme.colors.error,
        })
    }
}

/// The lines of an info body `width` columns wide, built top to bottom.
pub struct Info<'t> {
    width: usize,
    label_width: usize,
    wrap_values: bool,
    side_panel: bool,
    list_headings: bool,
    theme: &'t Theme,
    /// The gray of its words: its title, sections and plain values
    plain: Color,
    lines: Vec<Line<'static>>,
    blocks: Vec<InfoBlock>,
}

impl<'t> Info<'t> {
    pub const fn new(width: usize, theme: &'t Theme) -> Self {
        Self {
            width,
            label_width: LABEL_WIDTH,
            wrap_values: false,
            side_panel: false,
            list_headings: false,
            theme,
            plain: theme.colors.text,
            lines: Vec::new(),
            blocks: Vec::new(),
        }
    }

    /// Words in a side panel's gray, `list_primary`, a step under the
    /// chat's `text`, as the lists beside it read.
    #[must_use]
    pub const fn side_panel(mut self) -> Self {
        self.side_panel = true;
        self.plain = self.theme.colors.list_primary;
        self
    }

    /// Sections headed as a side panel's lists head theirs
    /// (`design::heading_text`): the title in capitals, in the secondary
    /// gray, from the column the section's facts and items start in, its
    /// note after it muted; no blank row above a section, so none follows
    /// the one before. Buttons follow the last section the same way, each
    /// label in that column too.
    #[must_use]
    pub const fn list_headings(mut self) -> Self {
        self.list_headings = true;
        self
    }

    /// Labels `columns` wide, for a document whose labels are longer.
    #[must_use]
    pub const fn label_width(mut self, columns: usize) -> Self {
        self.label_width = columns;
        self
    }

    /// Wrap long values under themselves instead of cutting them, for a
    /// view that shows the whole of what it describes.
    #[must_use]
    pub const fn wrap_values(mut self) -> Self {
        self.wrap_values = true;
        self
    }

    /// What the document describes, at its top, in its gray.
    pub fn title(&mut self, text: &str) {
        self.add(InfoBlock::Title(text.to_owned()));
    }

    /// How the thing is doing, under its title: the accent.
    pub fn status(&mut self, text: &str) {
        self.add(InfoBlock::Status(text.to_owned()));
    }

    /// A muted remark at the left edge, wrapped.
    pub fn note(&mut self, text: &str) {
        self.add(InfoBlock::Note(text.to_owned()));
    }

    /// A section's title, after a blank row unless it opens the document,
    /// then its muted `note`.
    pub fn section(&mut self, title: &str, note: Option<&str>) {
        self.add(InfoBlock::Section {
            title: title.to_owned(),
            note: note.map(str::to_owned),
        });
    }

    /// A section's title led by a status dot, after a blank row unless it
    /// opens the document, then its muted `note`: `● MERGED  a1b2c3d`.
    /// The dot is the one colored cell; the title is a list item's first
    /// line, in `list_primary` as every list's are, and is never bold.
    pub fn marked_section(&mut self, dot: StatusDot, title: &str, note: Option<&str>) {
        self.add(InfoBlock::MarkedSection {
            dot,
            title: title.to_owned(),
            note: note.map(str::to_owned),
        });
    }

    /// `  text`, indented like an item, in `foreground`: a line the
    /// pointer opens, underlined while it is `hovered`, as the chat's
    /// links are. Returns its index among the document's lines, for the
    /// caller to find it under the pointer.
    pub fn link(&mut self, text: &str, hovered: bool) -> usize {
        self.add(InfoBlock::Link {
            text: text.to_owned(),
            hovered,
        });
        self.lines.len() - 1
    }

    /// `  label     value`, like [`Self::fact`], with the value a link: in
    /// `foreground`, underlined while `hovered`, on one line however the
    /// document wraps values (cut to fit). Returns its index among the
    /// document's lines, as [`Self::link`] does.
    pub fn link_fact(&mut self, label: &str, value: &str, hovered: bool) -> usize {
        self.add_link_fact(label, value, (hovered, false))
    }

    /// [`Self::link_fact`] for a link to an agent: plain at rest, and in
    /// the accent and underlined while `hovered`, as the chat's agent codes
    /// light. Returns the line's index.
    pub fn agent_link_fact(&mut self, label: &str, value: &str, hovered: bool) -> usize {
        self.add_link_fact(label, value, (hovered, true))
    }

    fn add_link_fact(&mut self, label: &str, value: &str, (hovered, agent): (bool, bool)) -> usize {
        self.add(InfoBlock::LinkFact {
            label: label.to_owned(),
            value: value.to_owned(),
            hovered,
            agent,
        });
        self.lines.len() - 1
    }

    /// How many lines the document has so far: the index the next one
    /// gets.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// `  label     value`: the muted label in its column, then the value,
    /// cut to fit (or wrapped under itself, see [`Self::wrap_values`]). A
    /// fact without a value shows a muted `—`.
    pub fn fact(&mut self, label: &str, value: &str, kind: Value) {
        self.add(InfoBlock::Fact {
            label: label.to_owned(),
            value: value.to_owned(),
            kind,
        });
    }

    /// A [`Self::fact`] about a use: a bar `percent` full before the value.
    pub fn bar(&mut self, label: &str, percent: u8, value: &str, kind: Value) {
        self.add(InfoBlock::Bar {
            label: label.to_owned(),
            percent,
            value: value.to_owned(),
            kind,
        });
    }

    /// `  text  detail`: one thing a section lists, then an optional muted
    /// detail, which is cut first and dropped when there is no room.
    pub fn item(&mut self, text: &str, detail: Option<&str>) {
        self.add(InfoBlock::Item {
            text: text.to_owned(),
            detail: detail.map(str::to_owned),
        });
    }

    /// Each of `items` as an [`Self::item`], or `none`.
    pub fn items(&mut self, items: &[String]) {
        if items.is_empty() {
            self.none();
        }
        for item in items {
            self.item(item, None);
        }
    }

    /// `  none`, muted: a section with nothing in it.
    pub fn none(&mut self) {
        self.text("none", Value::Quiet);
    }

    /// Prose in a section, indented like its facts and wrapped. Blank
    /// lines in `text` are kept.
    pub fn text(&mut self, text: &str, kind: Value) {
        self.add(InfoBlock::Text {
            text: text.to_owned(),
            kind,
        });
    }

    /// `  ✓ name      detail`: an item marked by a glyph in `color`, the
    /// one colored cell, with a muted detail. Names are padded to
    /// `name_width` so the details line up.
    pub fn marked(
        &mut self,
        (glyph, color): (&str, Color),
        (name, name_width): (&str, usize),
        detail: &str,
    ) {
        self.add(InfoBlock::Marked {
            glyph: glyph.to_owned(),
            color,
            name: name.to_owned(),
            name_width,
            detail: detail.to_owned(),
        });
    }

    /// `[p] pull changes  [s] sleep`: the keys that work the thing, after
    /// a blank row, each key `primary` and its label muted.
    pub fn actions(&mut self, actions: &[(char, &str)]) {
        if actions.is_empty() {
            return;
        }
        let actions = actions
            .iter()
            .map(|(key, label)| (*key, (*label).to_owned()));
        self.add(InfoBlock::Actions(actions.collect()));
    }

    /// ` pull changes   sleep `: buttons that work the thing, each a small
    /// [`super::Button`], the one the pointer is over lit, as many to a
    /// line as fit, after a blank row (none with
    /// [`Self::list_headings`]). Returns where each is drawn, for the
    /// caller to find them under the pointer.
    pub fn buttons(&mut self, buttons: &[(&str, bool)]) -> Vec<ButtonSpot> {
        if buttons.is_empty() {
            return Vec::new();
        }
        let buttons: Vec<_> = buttons
            .iter()
            .map(|(label, hovered)| ((*label).to_owned(), *hovered))
            .collect();
        let spots = self.lay_out_buttons(&buttons);
        self.blocks.push(InfoBlock::Buttons(buttons));
        spots
    }

    /// `lines` already laid out, kept as they are: a row the document's
    /// blocks do not draw, such as a row back to a list.
    pub fn verbatim(&mut self, lines: impl IntoIterator<Item = Line<'static>>) {
        self.add(InfoBlock::Lines(lines.into_iter().collect()));
    }

    /// Lines drawn elsewhere, indented like a section's facts; they were
    /// laid out [`INDENT`] narrower than the document.
    pub fn indented(&mut self, lines: impl IntoIterator<Item = Line<'static>>) {
        self.add(InfoBlock::Indented(lines.into_iter().collect()));
    }

    /// Columns left for lines passed to [`Self::indented`].
    pub const fn indented_width(&self) -> usize {
        self.width.saturating_sub(INDENT.len())
    }

    pub fn blank(&mut self) {
        self.add(InfoBlock::Blank);
    }

    pub fn into_lines(self) -> Vec<Line<'static>> {
        self.lines
    }

    /// What the document was asked to show and how it sets it, which lays
    /// out again into its lines ([`InfoDoc::lines`]).
    #[must_use]
    pub fn into_doc(self) -> InfoDoc {
        self.into_parts().1
    }

    /// The document's lines, and what it was asked to show.
    #[must_use]
    pub fn into_parts(self) -> (Vec<Line<'static>>, InfoDoc) {
        let doc = InfoDoc {
            label_width: self.label_width,
            wrap_values: self.wrap_values,
            side_panel: self.side_panel,
            list_headings: self.list_headings,
            blocks: self.blocks,
        };
        (self.lines, doc)
    }

    fn add(&mut self, block: InfoBlock) {
        self.lay_out(&block);
        self.blocks.push(block);
    }

    /// `label` padded to the label column, with a space kept after it.
    fn label(&self, label: &str) -> Span<'static> {
        let label = truncate_line(label, self.label_width.saturating_sub(1));
        let pad = " ".repeat(self.label_width.saturating_sub(label.width()));
        Span::styled(format!("{label}{pad}"), self.muted())
    }

    fn plain(&self) -> Style {
        Style::default().fg(self.plain)
    }

    fn muted(&self) -> Style {
        Style::default().fg(self.theme.colors.muted)
    }
}

#[cfg(test)]
mod tests;
