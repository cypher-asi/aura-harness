//! File links in a block's prose given their owners: whose checkouts a
//! click looks in first (`app::file_links::owners`), from the agents its
//! paragraph names and the block's author.
//!
//! It runs once a block's lines are laid out and its agent codes are
//! links (`codes`), so the agents named are the links to them. A
//! paragraph is a run of prose rows with text; a list item starts one of
//! its own, as a row whose marker holds a bullet or a number. The rows are
//! read back as text, one after another, so a sentence wrapped over rows
//! reads whole.

use super::stream::Laid;
use crate::app::file_links::{owned_links, Placed};
use crate::app::LinkHit;
use crate::renderer::markdown::BULLETS;
use crate::renderer::text::display_width;
use ratatui::text::Line;
use std::ops::Range;

/// A paragraph of a block: its text, and where each of its rows starts
/// in it, by line of the block.
#[derive(Debug, Default)]
struct Paragraph {
    text: String,
    /// The line of each row, the byte its text starts at, and its length
    rows: Vec<(usize, usize, usize)>,
}

/// Give the file links of `laid`'s prose their owners: the agents named
/// in their paragraph, and `author`.
pub(super) fn own_file_links(laid: &mut Laid, author: Option<&str>) {
    let has_file = laid
        .links
        .iter()
        .any(|hit| crate::app::file_links::file_link_target(&hit.url).is_some());
    if !has_file {
        return;
    }
    for paragraph in paragraphs(laid) {
        let placed = placed_in(&paragraph, &laid.links);
        let placed: Vec<Placed<'_>> = placed
            .iter()
            .map(|(link, range, url)| Placed {
                link: *link,
                range: range.clone(),
                url,
            })
            .collect();
        let owned = owned_links(&paragraph.text, &placed, author);
        for (link, url) in owned {
            for hit in laid.links.iter_mut().filter(|hit| hit.link == link) {
                hit.url = url.clone();
            }
        }
    }
}

/// The paragraphs of `laid`'s prose.
fn paragraphs(laid: &Laid) -> Vec<Paragraph> {
    let mut paragraphs = Vec::new();
    let mut open: Option<Paragraph> = None;
    for (index, line) in laid.lines.iter().enumerate() {
        let text = text_of(line);
        let marker = laid.prose.get(index).copied().flatten();
        let Some(marker) = marker.filter(|_| !text.trim().is_empty()) else {
            paragraphs.extend(open.take());
            continue;
        };
        if starts_item(&text, marker) {
            paragraphs.extend(open.take());
        }
        let paragraph = open.get_or_insert_with(Paragraph::default);
        if !paragraph.text.is_empty() {
            paragraph.text.push('\n');
        }
        paragraph
            .rows
            .push((index, paragraph.text.len(), text.len()));
        paragraph.text.push_str(&text);
    }
    paragraphs.extend(open);
    paragraphs
}

/// The links of `hits` in `paragraph`: each one's number, the bytes of
/// its first piece and its URL.
fn placed_in(
    paragraph: &Paragraph,
    hits: &[LinkHit],
) -> Vec<(usize, Range<usize>, std::sync::Arc<str>)> {
    let mut placed: Vec<(usize, Range<usize>, std::sync::Arc<str>)> = Vec::new();
    for hit in hits {
        let Some(&(_, start, len)) = paragraph.rows.iter().find(|row| row.0 == hit.line) else {
            continue;
        };
        let row = &paragraph.text[start..start + len];
        let from = start + byte_at(row, usize::from(hit.x));
        let to = start + byte_at(row, usize::from(hit.x) + usize::from(hit.width));
        match placed.iter_mut().find(|(link, ..)| *link == hit.link) {
            Some((_, range, _)) if from < range.start => *range = from..to,
            Some(_) => {}
            None => placed.push((hit.link, from..to, hit.url.clone())),
        }
    }
    placed
}

/// Whether a row, whose text is `text` and whose marker takes `marker`
/// columns, starts a list item: its marker holds a bullet or a number.
fn starts_item(text: &str, marker: u16) -> bool {
    let prefix = &text[..byte_at(text, usize::from(marker))];
    BULLETS.iter().any(|bullet| prefix.contains(bullet))
        || prefix.bytes().any(|b| b.is_ascii_digit())
}

/// The text of `line`.
fn text_of(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

/// The byte of `text` that display column `column` starts at; its length
/// past its end.
fn byte_at(text: &str, column: usize) -> usize {
    let mut width = 0;
    for (at, c) in text.char_indices() {
        if width >= column {
            return at;
        }
        width += display_width(c.encode_utf8(&mut [0; 4]));
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::file_links::file_link_target;
    use std::sync::Arc;

    fn hit(line: usize, x: u16, width: u16, link: usize, url: &str) -> LinkHit {
        LinkHit {
            line,
            x,
            width,
            link,
            url: Arc::from(url),
        }
    }

    fn owners_of(laid: &Laid, link: usize) -> Vec<String> {
        let hit = laid.links.iter().find(|hit| hit.link == link).unwrap();
        file_link_target(&hit.url).unwrap().owners
    }

    #[test]
    fn a_path_takes_the_agent_named_in_its_sentence_then_the_author() {
        let mut laid = Laid::of(vec![
            Line::from("The plan is at x.plan.md in RUS765's"),
            Line::from("checkout. I changed a.rs too."),
            Line::from(""),
            Line::from("Then b.rs."),
        ]);
        laid.prose = vec![Some(0), Some(0), Some(0), Some(0)];
        laid.links = vec![
            hit(0, 15, 9, 0, "aura-file:x.plan.md"),
            hit(0, 28, 6, 1, "aura-agent:r765"),
            hit(1, 20, 4, 2, "aura-file:a.rs"),
            hit(3, 5, 4, 3, "aura-file:b.rs"),
        ];
        own_file_links(&mut laid, Some("coo2"));
        assert_eq!(owners_of(&laid, 0), ["r765", "coo2"]);
        assert_eq!(owners_of(&laid, 2), ["coo2", "r765"]);
        assert_eq!(owners_of(&laid, 3), ["coo2"], "another paragraph");
    }

    #[test]
    fn each_list_item_is_a_paragraph_of_its_own() {
        let mut laid = Laid::of(vec![
            Line::from("• RUS765 wrote a.rs"),
            Line::from("• RUS768 wrote b.rs"),
        ]);
        laid.prose = vec![Some(2), Some(2)];
        laid.links = vec![
            hit(0, 2, 6, 0, "aura-agent:r765"),
            hit(0, 15, 4, 1, "aura-file:a.rs"),
            hit(1, 2, 6, 2, "aura-agent:r768"),
            hit(1, 15, 4, 3, "aura-file:b.rs"),
        ];
        own_file_links(&mut laid, None);
        assert_eq!(owners_of(&laid, 1), ["r765"]);
        assert_eq!(owners_of(&laid, 3), ["r768"]);
    }

    #[test]
    fn a_column_maps_to_its_byte_past_wide_characters() {
        assert_eq!(byte_at("ab", 1), 1);
        assert_eq!(byte_at("•x", 1), "•".len());
        assert_eq!(byte_at("ab", 9), 2);
    }
}
