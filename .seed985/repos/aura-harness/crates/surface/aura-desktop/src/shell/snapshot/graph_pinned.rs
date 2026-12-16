//! The GRAPH tab's canvas, pinned: the quads the window draws for a flow
//! at rest, with a card selected, zoomed out and zoomed out to bars,
//! hashed and checked against the hash recorded before the canvas was
//! pulled out into a component of its own (`canvas::pen`,
//! `aura_ui_terminal::canvas::viewport`). A change here is a change to
//! how the graph looks.
//!
//! Glyphs are hashed by where they are drawn, their size and color, not
//! by where they sit in the atlas, which the tests on a thread share. So
//! every glyph must come from the bundled fonts: one a system font
//! supplies is drawn at another size on another machine.

use super::fixtures::seed;
use super::flows::flow;
use crate::geom::Point;
use crate::scene::{Layers, Quad};
use crate::shell::keys::Press;
use crate::shell::refresh::canvas_of;
use crate::shell::tests::{stage, Stage};
use aura_ui_terminal::{ChatTab, PaneSplits, PaneTab};
use winit::keyboard::NamedKey;

/// The hash of every state's quads. First taken on main before the
/// graph's canvas became a shared component; re-taken when the cards'
/// status marks (`✓`, `✗`, `●`) became the window's own shapes, as the
/// grid draws them (`CanvasPen::mark`). Written in Geist Mono, which has
/// no `✓` or `✗`, the `✓` came from whichever system font had it, so the
/// old hash held only on machines with the fonts of GitHub's runners
/// and failed on the user's computer, with the same drawing at every
/// commit back to Dec 4. Nothing else in the drawing changed.
const PINNED: u64 = 16_755_796_774_503_432_312;

/// FNV-1a over the bytes of what each quad draws.
fn hash_quads(hash: &mut u64, quads: &[Quad]) {
    let mut eat = |bytes: &[u8]| {
        for byte in bytes {
            *hash ^= u64::from(*byte);
            *hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };
    eat(&quads.len().to_le_bytes());
    for quad in quads {
        eat(&quad.x.to_le_bytes());
        eat(&quad.y.to_le_bytes());
        eat(&quad.w.to_le_bytes());
        eat(&quad.h.to_le_bytes());
        eat(&quad.color);
        eat(format!("{:?}", quad.fill).as_bytes());
        eat(&[quad.radius]);
    }
}

/// The canvas's quads in the tab in front, as the window draws them.
fn canvas_quads(h: &mut Stage) -> Layers {
    h.shell.frame(h.now);
    let shell = &h.shell;
    let canvas = canvas_of(shell.tabs.front(), (&shell.tui_theme, shell.palette))
        .expect("the canvas is on screen");
    let mut out = Layers::default();
    crate::text::with(|text| {
        canvas.quads(text, shell.metrics, Point::new(0.0, 0.0), &mut out);
    });
    out
}

fn add(hash: &mut u64, h: &mut Stage) {
    let quads = canvas_quads(h);
    assert!(!quads.under.is_empty(), "the canvas draws");
    hash_quads(hash, &quads.under);
    hash_quads(hash, &quads.over);
}

#[test]
fn the_graph_canvas_draws_as_it_did_before_the_canvas_was_shared() {
    let mut h = stage();
    seed(&mut h);
    // The right column as wide as it opened when the hash was taken, 24%
    // rounded down (a dragged share rounds to the nearest column): the
    // desktop now opens it wider for the side panel's full labels, which
    // narrows the chat and so the canvas, not how the graph draws.
    let splits = PaneSplits {
        right: Some(0.236),
        ..PaneSplits::default()
    };
    h.shell.tabs.front_mut().tui.set_pane_splits(splits);
    let graph = PaneTab::Chat(ChatTab::Graph);
    let tab = h.shell.chrome.spot(graph).expect("the tab is drawn");
    h.drag(tab, tab);
    flow(&mut h);

    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    add(&mut hash, &mut h);
    h.shell.key_pressed(&Press::of(NamedKey::Home), h.now);
    for _ in 0..3 {
        h.shell.key_pressed(&Press::of(NamedKey::ArrowDown), h.now);
    }
    add(&mut hash, &mut h);
    h.shell.tabs.front_mut().tui.zoom_flow(0.5, None);
    add(&mut hash, &mut h);
    h.shell.tabs.front_mut().tui.zoom_flow(0.5, None);
    add(&mut hash, &mut h);
    h.shell.tabs.front_mut().tui.zoom_flow(4.0, None);
    h.shell.tabs.front_mut().tui.pan_flow(1.5, 0.75);
    add(&mut hash, &mut h);
    assert_eq!(hash, PINNED, "the graph's canvas draws differently");
}
