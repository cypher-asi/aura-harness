//! Where the avatar boxes on screen link to: each row of a box beside a
//! header whose sender's name is a link (`BlockLines::sender_link`)
//! takes that link, so a click on the box opens the sender's chat as a
//! click on the name does (see `app::chat_links::avatars`).

use super::avatars::{AvatarRow, AVATAR_COLUMNS};
use crate::app::LinkHit;
use ratatui::layout::Rect;

/// The screen cells of each avatar row of `rows` (counted from the top
/// of `column`, the chat's text column, whose first row is chat line
/// `start`) with the link of the name on its header: `senders` holds
/// those links, `line` counted from the chat's first row. Nothing when
/// the `gutter` is too narrow to draw a box in.
pub(super) fn avatar_links(
    senders: &[LinkHit],
    rows: impl IntoIterator<Item = (usize, AvatarRow)>,
    (column, gutter): (Rect, u16),
    start: usize,
) -> Vec<(Rect, LinkHit)> {
    if gutter <= AVATAR_COLUMNS || column.x < gutter {
        return Vec::new();
    }
    rows.into_iter()
        .filter_map(|(row, edge)| {
            let header = (start + row).checked_sub(usize::from(edge == AvatarRow::Bottom))?;
            let hit = senders.iter().find(|hit| hit.line == header)?;
            let cells = Rect {
                x: column.x - gutter,
                y: column.y.saturating_add(u16::try_from(row).ok()?),
                width: AVATAR_COLUMNS,
                height: 1,
            };
            Some((cells, hit.clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn sender(line: usize) -> LinkHit {
        LinkHit {
            line,
            x: 0,
            width: 3,
            link: line,
            url: Arc::from(format!("aura-agent:{line}")),
        }
    }

    #[test]
    fn both_rows_of_a_box_take_the_link_of_the_header_beside_them() {
        let column = Rect::new(10, 2, 40, 20);
        let rows = [
            (0, AvatarRow::Bottom),
            (3, AvatarRow::Top),
            (4, AvatarRow::Bottom),
        ];
        let links = avatar_links(&[sender(7), sender(11)], rows, (column, 6), 8);
        let got: Vec<(Rect, usize)> = links
            .iter()
            .map(|(cells, hit)| (*cells, hit.line))
            .collect();
        assert_eq!(
            got,
            [
                (Rect::new(4, 2, 4, 1), 7),
                (Rect::new(4, 5, 4, 1), 11),
                (Rect::new(4, 6, 4, 1), 11),
            ]
        );
    }

    #[test]
    fn a_box_beside_a_plain_name_or_in_a_narrow_gutter_links_nowhere() {
        let column = Rect::new(10, 0, 40, 20);
        let rows = [(0, AvatarRow::Top), (1, AvatarRow::Bottom)];
        assert!(avatar_links(&[sender(5)], rows, (column, 6), 0).is_empty());
        assert!(avatar_links(&[sender(0)], rows, (column, 4), 0).is_empty());
    }
}
