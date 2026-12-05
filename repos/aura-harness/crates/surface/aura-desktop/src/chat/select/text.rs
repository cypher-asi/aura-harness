//! The chat's text as the painter lays it out, rebuilt from the doc, so
//! a selection's bytes mean the same in a block on screen and in one
//! scrolled away.
//!
//! An element's texts are its parts, numbered as the painter numbers
//! them: a list item's mark is part 0 and its words part 1; a code
//! block's lines are parts 1 and on (its language, part 0, is not
//! selected); a table's rows and the rows of steps, diffs and shell runs
//! are parts 0 and on; every other element (an inbox message's headline
//! among them) has one text, part 0. Rules and blank lines are an empty
//! part, so copying keeps their line.

use super::super::block::{list_mark, ERROR_MARK, NOTICE_MARK};
use super::super::code::table_rows;
use super::super::header::header_parts;
use super::Mark;
use aura_ui_terminal::view::chat::{ChatBlock, ChatDoc, Element, Span};
use ratatui::text::Line;

/// One text of an element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub element: usize,
    pub part: usize,
    pub text: String,
    /// What goes between it and the part before it in the same element
    pub join: &'static str,
}

/// Every text of `block`, in reading order.
pub fn parts(block: &ChatBlock) -> Vec<Part> {
    let mut parts = Vec::new();
    for (element, item) in block.elements.iter().enumerate() {
        let mut push = |part: usize, text: String, join: &'static str| {
            parts.push(Part {
                element,
                part,
                text,
                join,
            });
        };
        match item {
            Element::Header { sender, at_ms, .. } => {
                (header_parts(sender, *at_ms).into_iter())
                    .for_each(|(at, text, join)| push(at, text, join));
            }
            Element::Paragraph(spans)
            | Element::Inbox { spans, .. }
            | Element::Heading { spans, .. }
            | Element::Quote { spans, .. } => push(0, joined(spans), ""),
            Element::List {
                marker,
                task,
                spans,
                ..
            } => {
                push(0, list_mark(marker, *task), "");
                push(1, joined(spans), " ");
            }
            Element::Rule | Element::Space => push(0, String::new(), ""),
            Element::Code(code) => {
                for (row, line) in code.lines.iter().enumerate() {
                    push(row + 1, joined(line), "\n");
                }
            }
            Element::Table(table) => (table_rows(table).into_iter().enumerate())
                .for_each(|(row, text)| push(row, text, "\n")),
            Element::Attachments(_) | Element::PlanCard(_) => {}
            Element::Notice(spans) => push(0, format!("{NOTICE_MARK}{}", joined(spans)), ""),
            Element::Error(spans) => push(0, format!("{ERROR_MARK}{}", joined(spans)), ""),
            Element::Meta(meta) => push(0, meta.clone(), ""),
            Element::Mono(lines) => {
                for (row, line) in lines.iter().enumerate() {
                    push(row, line_text(line), "\n");
                }
            }
        }
    }
    parts
}

/// Text `part` of element `element` of `block`.
pub fn part_text(block: &ChatBlock, element: usize, part: usize) -> Option<String> {
    parts(block)
        .into_iter()
        .find(|text| text.element == element && text.part == part)
        .map(|text| text.text)
}

/// A row laid out in cells as text, its trailing blanks dropped.
pub fn line_text(line: &Line<'_>) -> String {
    let mut text: String = line
        .spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect();
    text.truncate(text.trim_end().len());
    text
}

fn joined(spans: &[Span]) -> String {
    spans.iter().map(|span| span.text.as_str()).collect()
}

/// `byte` within `text`, moved back to the start of its character.
pub fn clamp(text: &str, byte: usize) -> usize {
    let mut byte = byte.min(text.len());
    while !text.is_char_boundary(byte) {
        byte -= 1;
    }
    byte
}

/// The text of `doc` from `first` to `last`, which come in that order:
/// the texts of an element joined as it shows them, elements on lines of
/// their own and blocks parted by a blank line.
pub fn copied(doc: &ChatDoc, first: Mark, last: Mark) -> String {
    let index = |mark: &Mark| doc.blocks.iter().position(|block| block.id == mark.block);
    let (Some(from), Some(to)) = (index(&first), index(&last)) else {
        return String::new();
    };
    let start = (from, first.element, first.part);
    let end = (to, last.element, last.part);
    let mut out = String::new();
    let mut before: Option<(usize, usize)> = None;
    for (at, block) in doc.blocks.iter().enumerate().take(to + 1).skip(from) {
        for part in parts(block) {
            let key = (at, part.element, part.part);
            if key < start || key > end {
                continue;
            }
            let head = if key == start { first.byte } else { 0 };
            let tail = if key == end {
                last.byte
            } else {
                part.text.len()
            };
            let (head, tail) = (clamp(&part.text, head), clamp(&part.text, tail));
            match before {
                Some((block, _)) if block != at => out.push_str("\n\n"),
                Some((_, element)) if element != part.element => out.push('\n'),
                Some(_) => out.push_str(part.join),
                None => {}
            }
            out.push_str(&part.text[head..tail.max(head)]);
            before = Some((at, part.element));
        }
    }
    out
}
