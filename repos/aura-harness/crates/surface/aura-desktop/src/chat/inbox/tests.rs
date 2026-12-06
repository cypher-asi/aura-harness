use super::super::look::{ChatColors, Spacing};
use super::super::tests::{hosted, paint, paint_at};
use crate::chat::hits::{ChatHit, SpotKind};
use crate::chat::ChatPainter;
use crate::grid::{Metrics, Palette};
use crate::scene::{Layers, Quad};
use crate::shapes::{self, chevron_in, ChevronFace};
use crate::text::TextSystem;
use aura_ui::design::{FOLD, FOLD_MOTION};
use aura_ui_terminal::inbox::{header, InboxKind};
use aura_ui_terminal::view::chat::{ChatAction, ChatBlock, Element};
use aura_ui_terminal::{App, Message, MessageRole, Theme};
use std::time::Instant;
use zui::motion::Transition;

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

/// Carbon's fold chevron turned `degrees`, stamped where block `id`'s
/// chevron was last painted, through the atlas of `text`: the quads a
/// frame draws for it at that turn.
fn chevron_quads(painter: &ChatPainter, id: u64, text: &mut TextSystem, degrees: f32) -> Vec<Quad> {
    let (chevron, top) = painter.chevron_of(id).expect("a chevron drawn");
    let theme = Theme::by_name("cyber");
    let muted = ChatColors::of(&theme, Palette::from_theme(&theme)).muted;
    let cell = chevron.cell(Spacing::of(&Metrics::new(14.0)), top.round());
    let mut quads = Vec::new();
    let c = chevron_in(ChevronFace::Carbon, degrees);
    assert!(shapes::draw(&mut quads, text.atlas_mut(), c, cell, muted));
    quads
}

/// Whether `frame` draws every quad of `chevron`.
fn shows(frame: &Layers, chevron: &[Quad]) -> bool {
    !chevron.is_empty() && chevron.iter().all(|quad| frame.over.contains(quad))
}

/// Open or close the reply `id` with a click, as the window does.
fn toggle(app: &mut App, painter: &mut ChatPainter, id: u64) {
    assert!(app.chat_action(ChatAction::ToggleGroup { block: id }));
    painter.fold(id);
    hosted(app);
}

#[test]
fn the_replys_chevron_turns_down_with_the_fold_and_stays_there() {
    let (mut app, id) = replied();
    let (mut painter, mut text) = (ChatPainter::default(), TextSystem::new());
    let t0 = Instant::now();
    let (closed, _) = paint_at(&app, &mut painter, (&mut text, t0));
    let right = chevron_quads(&painter, id, &mut text, 0.0);
    assert!(shows(&closed, &right), "folded, it points right");

    toggle(&mut app, &mut painter, id);
    let (start, _) = paint_at(&app, &mut painter, (&mut text, t0));
    assert!(painter.folding(t0), "the fold is under way");
    let down = chevron_quads(&painter, id, &mut text, 90.0);
    assert!(shows(&start, &right), "as the click lands, still right");
    assert!(!shows(&start, &down), "the open chevron is left out");

    let third = t0 + FOLD / 3;
    let degrees = Transition::new(0.0, 90.0, t0, FOLD_MOTION).value(third);
    let part_way = chevron_in(ChevronFace::Carbon, degrees);
    assert_ne!(part_way, chevron_in(ChevronFace::Carbon, 0.0));
    assert_ne!(part_way, chevron_in(ChevronFace::Carbon, 90.0));
    let (part, _) = paint_at(&app, &mut painter, (&mut text, third));
    let turned = chevron_quads(&painter, id, &mut text, degrees);
    assert!(shows(&part, &turned), "a third in, turned {degrees}°");
    assert!(
        !shows(&part, &right) && !shows(&part, &down),
        "at neither end"
    );

    let done = t0 + FOLD;
    let (end, _) = paint_at(&app, &mut painter, (&mut text, done));
    assert!(!painter.folding(done), "over at FOLD");
    assert!(shows(&end, &down), "open, it points down");
    assert!(!shows(&end, &turned) && !shows(&end, &right));
}

#[test]
fn the_replys_chevron_closed_mid_turn_turns_back_from_where_it_is() {
    let (mut app, id) = replied();
    let (mut painter, mut text) = (ChatPainter::default(), TextSystem::new());
    let t0 = Instant::now();
    paint_at(&app, &mut painter, (&mut text, t0));
    toggle(&mut app, &mut painter, id);
    paint_at(&app, &mut painter, (&mut text, t0));
    let third = t0 + FOLD / 3;
    paint_at(&app, &mut painter, (&mut text, third));
    let reached = Transition::new(0.0, 90.0, t0, FOLD_MOTION).value(third);

    toggle(&mut app, &mut painter, id);
    let (back, _) = paint_at(&app, &mut painter, (&mut text, third));
    let there = chevron_quads(&painter, id, &mut text, reached);
    assert!(shows(&back, &there), "it goes on from {reached}°");

    let later = third + FOLD / 3;
    let degrees = Transition::new(reached, 0.0, third, FOLD_MOTION).value(later);
    assert!(degrees > 0.0 && degrees < reached, "{degrees}");
    let (part, _) = paint_at(&app, &mut painter, (&mut text, later));
    let turning = chevron_quads(&painter, id, &mut text, degrees);
    assert!(shows(&part, &turning), "on its way back, {degrees}°");

    let done = third + FOLD;
    let (end, _) = paint_at(&app, &mut painter, (&mut text, done));
    assert!(!painter.folding(done), "over at FOLD");
    let right = chevron_quads(&painter, id, &mut text, 0.0);
    assert!(shows(&end, &right), "folded again, it points right");
}

#[test]
fn a_follow_up_given_to_the_running_turn_opens_on_a_click_to_its_facts_and_body() {
    use aura_ui_terminal::events::{MailDelivery, SteeredMail, UiCommand};
    let mut app = App::new();
    let header = header(
        InboxKind::Request,
        "7a",
        "COO7",
        "coordinator",
        "PQ hardening",
    );
    app.process_command(UiCommand::MailSteered(SteeredMail {
        prompt: format!("{header}\n\nHarden phases 2 to 6."),
        delivery: MailDelivery::Injected,
    }));
    hosted(&mut app);
    let id = inbox_block(&app).id;
    let mut painter = ChatPainter::default();
    paint(&app, &mut painter);
    let at = painter
        .find(|hit| matches!(hit, ChatHit::Toggle { .. }))
        .expect("the headline toggles");
    let action = painter.hit(at).and_then(ChatHit::action);
    assert_eq!(action, Some(ChatAction::ToggleGroup { block: id }));

    toggle(&mut app, &mut painter, id);
    let paragraphs: Vec<String> = (inbox_block(&app).elements.iter())
        .filter_map(|element| match element {
            Element::Paragraph(spans) => Some(spans.iter().map(|s| s.text.as_str()).collect()),
            _ => None,
        })
        .collect();
    assert!(
        paragraphs[0].starts_with("From COO7, coordinator · delivery: inject · arrived "),
        "{paragraphs:?}"
    );
    assert_eq!(paragraphs[1], "Harden phases 2 to 6.");
}
