use super::super::tests::{hosted, paint};
use crate::chat::hits::{ChatHit, SpotKind};
use crate::chat::ChatPainter;
use aura_ui_terminal::inbox::{header, InboxKind};
use aura_ui_terminal::view::chat::{ChatAction, ChatBlock, Element};
use aura_ui_terminal::{App, Message, MessageRole};

/// A subject far longer than the chat's column.
fn subject() -> String {
    ["Check the Vercel deploy after the website moved to apps/web"; 5].join(" and ")
}

/// An app whose chat shows a reply from ENG19 about [`subject`], drawn
/// with the chat handed over; and its block's id.
fn replied() -> (App, u64) {
    let mut app = App::new();
    let header = header(InboxKind::Reply, "9", "ENG19", "engineer", &subject());
    let text = format!("{header}\n\nThe deploy is green.\n\nNothing else is left.");
    app.add_message(Message::new(MessageRole::User, &text));
    hosted(&mut app);
    let id = inbox_block(&app).id;
    (app, id)
}

/// The chat's block that is an inbox message.
fn inbox_block(app: &App) -> &ChatBlock {
    let doc = &app.chat_view().expect("handed over").doc;
    (doc.blocks.iter())
        .find(|block| (block.elements.iter()).any(|e| matches!(e, Element::Inbox { .. })))
        .expect("an inbox message")
}

#[test]
fn a_long_reply_is_prose_that_wraps_rather_than_a_cut_row_of_cells() {
    let (app, id) = replied();
    let mut painter = ChatPainter::default();
    paint(&app, &mut painter);
    let spots = painter.painted_spots();
    let (_, spots) = spots.iter().find(|(block, _)| *block == id).unwrap();
    assert!(
        !(spots.iter()).any(|spot| matches!(spot.kind, SpotKind::Cells { .. })),
        "no monospace rows"
    );
    let headline = (spots.iter())
        .find_map(|spot| match &spot.kind {
            SpotKind::Text {
                element: 1, layout, ..
            } => Some(layout),
            _ => None,
        })
        .expect("the headline as text, after the header");
    assert!(headline.lines.len() > 1, "it wraps");
    let Some(Element::Inbox { open: false, spans }) = inbox_block(&app).elements.get(1) else {
        panic!("a closed headline");
    };
    let text: String = spans.iter().map(|span| span.text.as_str()).collect();
    assert_eq!(text, format!("ENG19 replied: {}", subject()));
    assert!(spans[0].style.code, "the code in the terminal face");
}

#[test]
fn a_click_on_the_headline_opens_the_reply_and_its_body_follows() {
    let (mut app, id) = replied();
    let mut painter = ChatPainter::default();
    paint(&app, &mut painter);
    let closed = painter.bottom_of(id).unwrap() - painter.top_of(id).unwrap();
    let at = painter
        .find(|hit| matches!(hit, ChatHit::Toggle { .. }))
        .expect("the headline toggles");
    let action = painter.hit(at).and_then(ChatHit::action);
    assert_eq!(action, Some(ChatAction::ToggleGroup { block: id }));

    assert!(app.chat_action(ChatAction::ToggleGroup { block: id }));
    hosted(&mut app);
    let elements = &inbox_block(&app).elements;
    assert!(
        matches!(elements.get(1), Some(Element::Inbox { open: true, .. })),
        "{elements:#?}"
    );
    assert!(
        elements
            .iter()
            .any(|e| matches!(e, Element::Paragraph(s) if s[0].text.contains("green"))),
        "{elements:#?}"
    );
    paint(&app, &mut painter);
    let open = painter.bottom_of(id).unwrap() - painter.top_of(id).unwrap();
    assert!(open > closed, "{open} against {closed}");
}
