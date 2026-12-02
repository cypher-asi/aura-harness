//! Markdown as the chat's elements (see [`crate::view::chat`]), for a
//! front end that lays text out itself.
//!
//! It reads the lines the way [`super::render_markdown_linked`] does: the
//! same blocks, the same fields plan, the same inline parser and the
//! same blank rows between blocks, so both front ends part a reply the
//! same way. Wrapping is left to the front end.

use super::inline::{parse_linked, Linked};
use super::urls::linked_plain;
use super::{expand_tabs, fields, heading, is_inline_code, is_rule, item_spans, list_item, table};
use super::{Block, Breaks, BULLETS};
use crate::components::syntax::{syntax_for_token, LineHighlighter};
use crate::view::chat::{CodeView, Element, Span, SpanStyle, TableView};
use crate::Theme;
use ratatui::style::{Modifier, Style};
use std::borrow::Cow;
use std::sync::Arc;

/// Elements made so far and where their links go.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct DocText {
    pub(crate) elements: Vec<Element>,
    pub(crate) links: Vec<Arc<str>>,
}

/// How a span the terminal styled is set.
pub(crate) fn style_of(style: Style, theme: &Theme) -> SpanStyle {
    let has = |modifier| style.add_modifier.contains(modifier);
    SpanStyle {
        fg: style.fg,
        bg: style.bg,
        bold: has(Modifier::BOLD),
        italic: has(Modifier::ITALIC),
        strike: has(Modifier::CROSSED_OUT),
        code: is_inline_code(style, theme),
    }
}

impl DocText {
    /// `linked` as spans, its links numbered after the ones kept.
    fn spans(&mut self, linked: Linked, theme: &Theme) -> Vec<Span> {
        let offset = self.links.len();
        self.links.extend(linked.urls);
        linked
            .spans
            .into_iter()
            .zip(linked.links)
            .map(|(span, link)| Span {
                text: span.content.into_owned(),
                style: style_of(span.style, theme),
                link: link.map(|link| link + offset),
            })
            .collect()
    }

    /// `text` as written, each web address in it a link in `link_style`.
    pub(crate) fn plain_linked(
        &mut self,
        text: &str,
        (style, link_style): (Style, Style),
        theme: &Theme,
    ) -> Vec<Span> {
        let linked = linked_plain(text, style, link_style);
        self.spans(linked, theme)
    }

    /// The markdown `lines` (no fenced code) as elements, text in `base`,
    /// `breaks` saying what a line break between two lines of text means.
    pub(crate) fn markdown(
        &mut self,
        lines: &[&str],
        (base, theme): (Style, &Theme),
        breaks: Breaks,
    ) {
        let expanded: Vec<Cow<'_, str>> = lines.iter().map(|line| expand_tabs(line)).collect();
        let lines: Vec<&str> = expanded.iter().map(AsRef::as_ref).collect();
        let plan = fields::plan(&lines);
        let start = self.elements.len();
        let mut previous = None;
        let mut i = 0;
        while i < lines.len() {
            if plan[i].skip {
                i += 1;
                continue;
            }
            let table = table::starts_at(&lines, i);
            let block = if table {
                Some(Block::Table)
            } else {
                Block::of(lines[i], previous)
            };
            let parted = plan[i].gap || Block::parts(previous, block, breaks);
            let after_text = self.elements[start..]
                .last()
                .is_some_and(|last| *last != Element::Space);
            if parted && after_text {
                self.elements.push(Element::Space);
            }
            previous = block;
            if table {
                let end = table::end(&lines, i);
                self.table(&lines[i..end], base, theme);
                i = end;
            } else {
                self.line(lines[i], (base, theme));
                i += 1;
            }
        }
    }

    /// One line of markdown, as [`super::render_block_line`] reads it.
    fn line(&mut self, line: &str, (base, theme): (Style, &Theme)) {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let element = if trimmed.is_empty() {
            Element::Space
        } else if let Some((level, title)) = heading(trimmed) {
            let linked = parse_linked(title, base.fg(theme.colors.text), theme);
            Element::Heading {
                level: u8::try_from(level).unwrap_or(6),
                spans: self.spans(linked, theme),
            }
        } else if is_rule(trimmed) {
            Element::Rule
        } else if trimmed.starts_with('>') {
            self.quote(trimmed, (base, theme))
        } else if let Some(item) = list_item(trimmed) {
            let marker = if item.ordered {
                item.marker.to_string()
            } else {
                BULLETS[(indent / 2) % BULLETS.len()].to_string()
            };
            let linked = item_spans(&item, base, theme);
            Element::List {
                marker,
                depth: u16::try_from(indent / 2).unwrap_or(u16::MAX),
                task: item.task,
                spans: self.spans(linked, theme),
            }
        } else {
            let linked = parse_linked(trimmed, base, theme);
            Element::Paragraph(self.spans(linked, theme))
        };
        self.elements.push(element);
    }

    /// A quoted line: its bars counted, its text in italics.
    fn quote(&mut self, line: &str, (base, theme): (Style, &Theme)) -> Element {
        let mut depth = 0_u16;
        let mut rest = line;
        while let Some(inner) = rest.trim_start().strip_prefix('>') {
            depth = depth.saturating_add(1);
            rest = inner.strip_prefix(' ').unwrap_or(inner);
        }
        let linked = parse_linked(rest.trim(), base.add_modifier(Modifier::ITALIC), theme);
        Element::Quote {
            depth,
            spans: self.spans(linked, theme),
        }
    }

    /// A pipe table, `rows` its header, separator and body rows.
    fn table(&mut self, rows: &[&str], base: Style, theme: &Theme) {
        let parts = table::parts(rows, base, theme);
        let cells = |row: Vec<Vec<ratatui::text::Span<'static>>>| -> Vec<Vec<Span>> {
            row.into_iter()
                .map(|cell| {
                    cell.into_iter()
                        .map(|span| Span::plain(span.content, style_of(span.style, theme)))
                        .collect()
                })
                .collect()
        };
        self.elements.push(Element::Table(TableView {
            header: cells(parts.header),
            rows: parts.body.into_iter().map(cells).collect(),
            alignments: parts.aligns,
        }));
    }

    /// A fenced code block of `lines` in `language`, highlighted as the
    /// terminal highlights a line on its own.
    pub(crate) fn code(&mut self, language: &str, lines: &[&str], theme: &Theme) {
        let syntax = syntax_for_token(language.trim());
        let mut highlighter = syntax.map(LineHighlighter::new);
        let highlighted = lines
            .iter()
            .map(|line| match &mut highlighter {
                Some(highlighter) => highlighter
                    .spans(line, theme)
                    .into_iter()
                    .map(|span| Span::plain(span.content, style_of(span.style, theme)))
                    .collect(),
                None => vec![Span::plain(*line, SpanStyle::default())],
            })
            .collect();
        self.elements.push(Element::Code(CodeView {
            language: language.trim().to_string(),
            lines: highlighted,
            copy: Arc::from(lines.join("\n")),
        }));
    }
}
