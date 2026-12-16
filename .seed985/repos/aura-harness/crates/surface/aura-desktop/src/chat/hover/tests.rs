//! The link under the pointer in the painted chat is underlined in its
//! own color, and no other link is.

use super::super::tests::{hosted, paint_hovering};
use super::super::{ChatColors, ChatPainter};
use crate::geom::Point;
use crate::scene::{Layers, Quad};
use crate::text::TextSystem;
use aura_ui::events::{AgentSummary, UiCommand};
use aura_ui_terminal::{App, Message, MessageRole, Theme};

const URL: &str = "https://example.com/docs";

/// A hosted chat whose reply holds a web link and `RUS207`, an agent the
/// app lists.
fn chat() -> App {
    let mut app = App::new();
    app.process_command(UiCommand::SetAgents(vec![AgentSummary {
        id: "bb02".into(),
        name: "rust-engineer #207".into(),
        code: Some("RUS207".into()),
        definition: Some("rust-engineer".into()),
        running: true,
        ..AgentSummary::default()
    }]));
    let reply = format!("Read [the docs]({URL}) first, then ask RUS207 about it.");
    app.add_message(Message::new(MessageRole::Assistant, &reply));
    hosted(&mut app);
    app
}

/// The block and index of the link going to `url`.
fn link_to(app: &App, url: &str) -> (u64, usize) {
    let view = app.chat_view().expect("handed over");
    view.doc
        .blocks
        .iter()
        .find_map(|block| {
            let index = block.links.iter().position(|link| link.as_ref() == url)?;
            Some((block.id, index))
        })
        .unwrap_or_else(|| panic!("no link to {url}"))
}

/// The quads the chat paints with the pointer on `hovered` that it does
/// not paint at rest.
fn underline(app: &App, hovered: (u64, usize)) -> (Vec<Quad>, ChatPainter) {
    let mut text = TextSystem::new();
    let mut painter = ChatPainter::default();
    let (rest, _) = paint_hovering(app, &mut painter, (&mut text, None));
    let (lit, _): (Layers, _) = paint_hovering(app, &mut painter, (&mut text, Some(hovered)));
    let added = (lit.under.iter())
        .filter(|quad| !rest.under.contains(quad))
        .copied()
        .collect();
    (added, painter)
}

/// Whether each of `quads` sits right under link `link`'s text.
#[allow(clippy::cast_precision_loss)]
fn under_link(painter: &ChatPainter, quads: &[Quad], (block, link): (u64, usize)) -> bool {
    quads.iter().all(|quad| {
        let x = quad.x as f32 + quad.w as f32 / 2.0;
        let above = Point::new(x, quad.y as f32 - 4.0);
        matches!(
            painter.hit(above),
            Some(super::super::hits::ChatHit::Link { block: b, link: l }) if (b, l) == (block, link)
        )
    })
}

fn accent() -> [u8; 4] {
    let theme = Theme::by_name("cyber");
    ChatColors::term(Some(theme.colors.success), [0; 4])
}

fn secondary() -> [u8; 4] {
    let theme = Theme::by_name("cyber");
    ChatColors::term(Some(theme.colors.secondary), [0; 4])
}

#[test]
fn nothing_is_underlined_at_rest() {
    let app = chat();
    let mut painter = ChatPainter::default();
    let mut text = TextSystem::new();
    let (once, _) = paint_hovering(&app, &mut painter, (&mut text, None));
    let (again, _) = paint_hovering(&app, &mut painter, (&mut text, None));
    assert_eq!(once.under, again.under);
}

#[test]
fn the_web_link_under_the_pointer_is_underlined_thinly_in_its_color() {
    let app = chat();
    let docs = link_to(&app, URL);
    let (added, painter) = underline(&app, docs);
    assert!(!added.is_empty(), "an underline");
    assert!(added.iter().all(|quad| quad.h == 1), "{added:?}");
    assert!(
        added.iter().all(|quad| quad.color != accent()),
        "not the accent"
    );
    assert!(under_link(&painter, &added, docs), "{added:?}");
}

#[test]
fn an_agent_code_under_the_pointer_is_underlined_in_its_secondary_gray() {
    let app = chat();
    let code = link_to(&app, "aura-agent:bb02");
    let (added, painter) = underline(&app, code);
    assert_eq!(added.len(), 1, "one line: {added:?}");
    assert_eq!(added[0].color, secondary());
    assert_ne!(added[0].color, accent());
    assert!(under_link(&painter, &added, code), "{added:?}");
    let docs = link_to(&app, URL);
    assert!(
        !under_link(&painter, &added, docs),
        "the web link beside it stays as it was"
    );
}
