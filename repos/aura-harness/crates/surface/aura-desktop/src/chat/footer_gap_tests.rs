//! The turn's footer is painted one blank line under the reply's last
//! text, whatever the reply ends with.

use super::hits::{Spot, SpotKind};
use super::tests::{hosted, paint};
use super::ChatPainter;
use crate::grid::Metrics;
use aura_ui_terminal::view::chat::Element;
use aura_ui_terminal::{App, Message, MessageRole};

/// The lowest edge of element `element`'s text in `spots`, or its top
/// with `top`.
fn edge_of(spots: &[Spot], element: usize, top: bool) -> f32 {
    let edges = spots.iter().filter_map(|spot| match spot.kind {
        SpotKind::Text { element: e, .. } if e == element => {
            Some(if top { spot.rect[1] } else { spot.rect[3] })
        }
        _ => None,
    });
    let edge = if top {
        edges.reduce(f32::min)
    } else {
        edges.reduce(f32::max)
    };
    edge.unwrap_or_else(|| panic!("no text in element {element}: {spots:?}"))
}

/// The gap, in pixels, between the last content of a reply saying
/// `reply` and its footer.
fn gap_over_footer(reply: &str) -> f32 {
    let mut app = App::new();
    app.add_message(Message::new(MessageRole::User, "finish it"));
    let mut answer = Message::new(MessageRole::Assistant, reply);
    answer.set_model("claude-sonnet");
    app.add_message(answer);
    hosted(&mut app);
    let mut painter = ChatPainter::default();
    paint(&app, &mut painter);
    let view = app.chat_view().expect("the chat is handed over");
    let block = view.doc.blocks.last().expect("the reply");
    let meta = (block.elements.iter())
        .position(|element| matches!(element, Element::Meta(_)))
        .expect("the footer");
    assert!(
        matches!(block.elements.get(meta - 1), Some(Element::Space)),
        "a space over the footer: {:?}",
        block.elements
    );
    let spots = painter.painted_spots();
    let (_, spots) = (spots.iter())
        .find(|(id, _)| *id == block.id)
        .expect("the reply painted");
    edge_of(spots, meta, true) - edge_of(spots, meta - 2, false)
}

#[test]
fn the_footer_sits_one_line_under_a_reply_ending_in_text_or_a_list() {
    let line = Metrics::new(14.0).cell.height;
    for (ending, reply) in [("text", "All done."), ("list", "Done:\n\n- one\n- two")] {
        let gap = gap_over_footer(reply);
        assert!(
            (gap - line).abs() < 1.0,
            "{ending}: a gap of {gap} px, not one line of {line}"
        );
    }
}
