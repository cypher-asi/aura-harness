//! Each block's lines, in the order they are added.

use super::doc::{ButtonSpot, InfoBlock};
use super::text::{truncate_line, wrap};
use super::{Info, Value, BAR_WIDTH, BUTTON_GAP, INDENT, MIN_DETAIL};
use crate::components::{Button, ButtonContent, StatusDot};
use crate::design::{self, ButtonSize};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use unicode_width::UnicodeWidthStr;

impl Info<'_> {
    /// Add `block`'s lines at the document's end.
    pub(super) fn lay_out(&mut self, block: &InfoBlock) {
        match block {
            InfoBlock::Title(text) => self.flush(text, self.plain()),
            InfoBlock::Status(text) => {
                self.flush(text, Style::default().fg(self.theme.colors.success));
            }
            InfoBlock::Note(text) => self.lay_out_note(text),
            InfoBlock::Section { title, note } => self.lay_out_section(title, note.as_deref()),
            InfoBlock::MarkedSection { dot, title, note } => {
                self.lay_out_marked_section(*dot, title, note.as_deref());
            }
            InfoBlock::Link { text, hovered } => self.lay_out_link(text, *hovered),
            InfoBlock::LinkFact {
                label,
                value,
                hovered,
                agent,
            } => self.lay_out_link_fact(label, value, (*hovered, *agent)),
            InfoBlock::Fact { label, value, kind } => self.lay_out_fact(label, value, *kind),
            InfoBlock::Bar {
                label,
                percent,
                value,
                kind,
            } => self.lay_out_bar(label, *percent, value, *kind),
            InfoBlock::Item { text, detail } => self.lay_out_item(text, detail.as_deref()),
            InfoBlock::Text { text, kind } => self.lay_out_text(text, *kind),
            InfoBlock::Marked {
                glyph,
                color,
                name,
                name_width,
                detail,
            } => self.lay_out_marked((glyph, *color), (name, *name_width), detail),
            InfoBlock::Actions(actions) => self.lay_out_actions(actions),
            InfoBlock::Buttons(buttons) => {
                self.lay_out_buttons(buttons);
            }
            InfoBlock::Indented(lines) => self.lay_out_indented(lines),
            InfoBlock::Lines(lines) => self.lines.extend(lines.iter().cloned()),
            InfoBlock::Blank => self.push_blank(),
        }
    }

    fn lay_out_note(&mut self, text: &str) {
        let style = self.muted();
        for line in wrap(text, self.width) {
            self.lines.push(Line::from(Span::styled(line, style)));
        }
    }

    fn lay_out_section(&mut self, title: &str, note: Option<&str>) {
        if self.list_headings {
            self.lay_out_heading(title, note);
            return;
        }
        if !self.lines.is_empty() {
            self.push_blank();
        }
        let title = truncate_line(title, self.width);
        let room = self.width.saturating_sub(title.width() + 2);
        let mut spans = vec![Span::styled(title, self.plain())];
        if let Some(note) = note.filter(|_| room > 0) {
            spans.push(Span::styled(
                format!("  {}", truncate_line(note, room)),
                self.muted(),
            ));
        }
        self.lines.push(Line::from(spans));
    }

    /// A section's heading as a list's: [`INDENT`], the title in
    /// capitals in the heading gray, then its muted note; no blank row
    /// above it.
    fn lay_out_heading(&mut self, title: &str, note: Option<&str>) {
        let room = self.width.saturating_sub(INDENT.len());
        let title = truncate_line(&title.to_uppercase(), room);
        let room = room.saturating_sub(title.width() + 2);
        let mut spans = vec![
            Span::raw(INDENT),
            Span::styled(title, design::heading_text(self.theme)),
        ];
        if let Some(note) = note.filter(|_| room > 0) {
            spans.push(Span::styled(
                format!("  {}", truncate_line(note, room)),
                self.muted(),
            ));
        }
        self.lines.push(Line::from(spans));
    }

    fn lay_out_marked_section(&mut self, dot: StatusDot, title: &str, note: Option<&str>) {
        if !self.lines.is_empty() && !self.list_headings {
            self.push_blank();
        }
        let lead = dot.glyph().width() + 1;
        let title = truncate_line(title, self.width.saturating_sub(lead));
        let room = self.width.saturating_sub(lead + title.width() + 2);
        let mut spans = vec![
            dot.span(self.theme),
            Span::raw(" "),
            Span::styled(title, Style::default().fg(self.theme.colors.list_primary)),
        ];
        if let Some(note) = note.filter(|note| room > 0 && !note.trim().is_empty()) {
            spans.push(Span::styled(
                format!("  {}", truncate_line(note, room)),
                self.muted(),
            ));
        }
        self.lines.push(Line::from(spans));
    }

    fn lay_out_link(&mut self, text: &str, hovered: bool) {
        let text = truncate_line(text, self.width.saturating_sub(INDENT.len()));
        let style = if hovered {
            self.plain().add_modifier(Modifier::UNDERLINED)
        } else {
            self.plain()
        };
        self.lines.push(Line::from(vec![
            Span::raw(INDENT),
            Span::styled(text, style),
        ]));
    }

    /// A fact line whose value is a link, plain until it is `hovered`,
    /// then underlined, and in the accent too for an `agent`.
    fn lay_out_link_fact(&mut self, label: &str, value: &str, (hovered, agent): (bool, bool)) {
        let hover = if agent {
            self.plain()
                .fg(self.theme.colors.success)
                .add_modifier(Modifier::UNDERLINED)
        } else {
            self.plain().add_modifier(Modifier::UNDERLINED)
        };
        let room = self.width.saturating_sub(INDENT.len() + self.label_width);
        let style = if hovered { hover } else { self.plain() };
        let label = self.label(label);
        self.lines.push(Line::from(vec![
            Span::raw(INDENT),
            label,
            Span::styled(truncate_line(value, room), style),
        ]));
    }

    fn lay_out_fact(&mut self, label: &str, value: &str, kind: Value) {
        let (value, kind) = if value.trim().is_empty() {
            ("—", Value::Quiet)
        } else {
            (value, kind)
        };
        let lead = INDENT.len() + self.label_width;
        let room = self.width.saturating_sub(lead);
        let style = kind.style(self.theme, self.plain);
        let label = self.label(label);
        if !self.wrap_values {
            self.lines.push(Line::from(vec![
                Span::raw(INDENT),
                label,
                Span::styled(truncate_line(value, room), style),
            ]));
            return;
        }
        let mut first = Some(label);
        for chunk in wrap(value, room) {
            let lead = match first.take() {
                Some(label) => vec![Span::raw(INDENT), label],
                None => vec![Span::raw(" ".repeat(lead))],
            };
            let mut spans = lead;
            spans.push(Span::styled(chunk, style));
            self.lines.push(Line::from(spans));
        }
    }

    fn lay_out_bar(&mut self, label: &str, percent: u8, value: &str, kind: Value) {
        let filled = (usize::from(percent) * BAR_WIDTH)
            .div_ceil(100)
            .min(BAR_WIDTH);
        let room = self
            .width
            .saturating_sub(INDENT.len() + self.label_width + BAR_WIDTH + 1);
        let label = self.label(label);
        self.lines.push(Line::from(vec![
            Span::raw(INDENT),
            label,
            Span::styled(
                "█".repeat(filled),
                Style::default().fg(self.theme.colors.success),
            ),
            Span::styled(
                "░".repeat(BAR_WIDTH - filled),
                Style::default().fg(self.theme.colors.faint),
            ),
            Span::raw(" "),
            Span::styled(
                truncate_line(value, room),
                kind.style(self.theme, self.plain),
            ),
        ]));
    }

    fn lay_out_item(&mut self, text: &str, detail: Option<&str>) {
        let room = self.width.saturating_sub(INDENT.len());
        let text = truncate_line(text, room);
        let left = room.saturating_sub(text.width() + 2);
        let mut spans = vec![Span::raw(INDENT), Span::styled(text, self.plain())];
        if let Some(detail) = detail.filter(|detail| !detail.is_empty() && left >= MIN_DETAIL) {
            spans.push(Span::styled(
                format!("  {}", truncate_line(detail, left)),
                self.muted(),
            ));
        }
        self.lines.push(Line::from(spans));
    }

    fn lay_out_text(&mut self, text: &str, kind: Value) {
        let room = self.width.saturating_sub(INDENT.len());
        let style = kind.style(self.theme, self.plain);
        for paragraph in text.lines() {
            if paragraph.trim().is_empty() {
                self.push_blank();
                continue;
            }
            for line in wrap(paragraph, room) {
                self.lines.push(Line::from(vec![
                    Span::raw(INDENT),
                    Span::styled(line, style),
                ]));
            }
        }
    }

    fn lay_out_marked(
        &mut self,
        (glyph, color): (&str, Color),
        (name, name_width): (&str, usize),
        detail: &str,
    ) {
        let name = truncate_line(name, name_width);
        let pad = " ".repeat(name_width.saturating_sub(name.width()));
        let used = INDENT.len() + glyph.width() + 1 + name_width + 2;
        let detail = truncate_line(detail, self.width.saturating_sub(used));
        self.lines.push(Line::from(vec![
            Span::raw(INDENT),
            Span::styled(glyph.to_string(), Style::default().fg(color)),
            Span::raw(" "),
            Span::styled(format!("{name}{pad}"), self.plain()),
            Span::raw("  "),
            Span::styled(detail, self.muted()),
        ]));
    }

    fn lay_out_actions(&mut self, actions: &[(char, String)]) {
        if actions.is_empty() {
            return;
        }
        if !self.lines.is_empty() {
            self.push_blank();
        }
        let mut spans = Vec::new();
        for (index, (key, label)) in actions.iter().enumerate() {
            if index > 0 {
                spans.push(Span::raw("  "));
            }
            spans.push(Span::styled(
                format!("[{key}]"),
                Style::default().fg(self.theme.colors.primary),
            ));
            spans.push(Span::styled(format!(" {label}"), self.muted()));
        }
        self.lines.push(Line::from(spans));
    }

    /// The buttons' lines, and where each button is: [`Button`]s, small,
    /// lit under the pointer, as many to a line as fit. After a blank row,
    /// from the left edge; with list headings, right under the last
    /// section with each label in its facts' column.
    pub(super) fn lay_out_buttons(&mut self, buttons: &[(String, bool)]) -> Vec<ButtonSpot> {
        if buttons.is_empty() {
            return Vec::new();
        }
        let lead = if self.list_headings {
            INDENT.len().saturating_sub(ButtonSize::Small.padding())
        } else {
            if !self.lines.is_empty() {
                self.push_blank();
            }
            0
        };
        let top = self.lines.len();
        let mut lines: Vec<Vec<Span<'static>>> = Vec::new();
        let mut spots = Vec::new();
        let mut column = 0;
        for (label, hovered) in buttons {
            let button = Button::new(ButtonContent::Label(label.clone()), ButtonSize::Small)
                .with_hover(*hovered);
            let width = button.width();
            match lines.last_mut() {
                Some(spans) if column + BUTTON_GAP.len() + width <= self.width => {
                    spans.push(Span::raw(BUTTON_GAP));
                    column += BUTTON_GAP.len();
                }
                _ => {
                    lines.push(vec![Span::raw(" ".repeat(lead))]);
                    column = lead;
                }
            }
            let at = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
            spots.push((top + lines.len() - 1, at(column), at(width)));
            if let Some(spans) = lines.last_mut() {
                spans.push(button.span(self.theme, false, Style::default()));
            }
            column += width;
        }
        self.lines.extend(lines.into_iter().map(Line::from));
        spots
    }

    fn lay_out_indented(&mut self, lines: &[Line<'static>]) {
        for line in lines {
            let mut line = line.clone();
            line.spans.insert(0, Span::raw(INDENT));
            self.lines.push(line);
        }
    }

    fn push_blank(&mut self) {
        self.lines.push(Line::default());
    }

    fn flush(&mut self, text: &str, style: Style) {
        let text = truncate_line(text, self.width);
        self.lines.push(Line::from(Span::styled(text, style)));
    }
}
