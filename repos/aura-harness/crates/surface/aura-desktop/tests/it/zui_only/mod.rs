//! Nothing draws outside zui: no file of the app's UI paints the
//! window's quads or the terminal's cells itself, but through a zui
//! display list (`repos/zui/docs/design.md` §7).
//!
//! The test reads the source of the desktop app and the UI crates,
//! leaving out tests, and finds every file that calls a painting
//! primitive: a quad's (`fill(`, `fill_round(`, `Quad::solid(`,
//! `Quad {`, `icon_in(`, `stamp(`, `.write(&mut`) or a cell's
//! (`render_widget`, `render_stateful_widget`, `set_string`, `set_line`,
//! `set_span`, `cell_mut`, `set_symbol`, a buffer's `set_style`). A
//! file of the backend, which turns display lists into quads and cells,
//! is exempt ([`BACKEND`]).
//! Every other file that paints must be on the [`allowlist`], each entry
//! tagged with the migration batch that moves it onto zui; and every
//! file on it must still paint, so the list only shrinks. Batch 11
//! emptied it, and it stays empty.

mod allowlist;
mod scan;

use std::collections::BTreeSet;

/// The backend: the files that turn display lists into quads and cells,
/// and the primitives they draw with. Each with why it may paint.
const BACKEND: &[(&str, &str)] = &[
    (
        "crates/surface/aura-desktop/src/zui_paint/",
        "zui's painter for the window",
    ),
    (
        "crates/ui/aura-ui-widgets/src/zui_look/",
        "zui's painter for the terminal's cells",
    ),
    (
        "crates/surface/aura-desktop/src/scene.rs",
        "the quad and its fills",
    ),
    (
        "crates/surface/aura-desktop/src/raster/",
        "the CPU rasterizer",
    ),
    ("crates/surface/aura-desktop/src/gpu/", "the GPU renderer"),
    (
        "crates/surface/aura-desktop/src/text/",
        "the text system, which writes glyph quads",
    ),
    (
        "crates/surface/aura-desktop/src/shapes/mod.rs",
        "stamping a drawn shape into the atlas",
    ),
    (
        "crates/surface/aura-desktop/src/shapes/icon.rs",
        "stamping an icon",
    ),
    (
        "crates/surface/aura-desktop/src/shapes/cells.rs",
        "box-drawing characters as shapes",
    ),
    (
        "crates/surface/aura-desktop/src/shapes/pen.rs",
        "the pen shapes are drawn with",
    ),
    (
        "crates/surface/aura-desktop/src/shapes/outline.rs",
        "the outlines shapes are made of",
    ),
    (
        "crates/surface/aura-desktop/src/shapes/popup.rs",
        "stamping a popup card's edges and corners",
    ),
    (
        "crates/surface/aura-desktop/src/grid.rs",
        "the cell grid the terminal UI renders into",
    ),
    (
        "crates/surface/aura-desktop/src/viewer/mod.rs",
        "the lightbox's image: its picture quad",
    ),
    (
        "crates/surface/aura-desktop/src/shell/overview/cache.rs",
        "the overview's images: the thumbnails' quads",
    ),
    (
        "crates/surface/aura-desktop/src/chat/attach/picture.rs",
        "the chat's thumbnails: their picture quads",
    ),
    (
        "crates/surface/aura-desktop/src/shell/overview/compose.rs",
        "the overview's scene: the live desktop's page under its zoom",
    ),
];

/// The folders scanned, from the harness's root.
const SCANNED: &[&str] = &[
    "crates/surface/aura-desktop/src",
    "crates/ui/aura-ui/src",
    "crates/ui/aura-ui-terminal/src",
    "crates/ui/aura-ui-widgets/src",
];

fn is_backend(path: &str) -> bool {
    BACKEND.iter().any(|(prefix, _)| path.starts_with(prefix))
}

/// Every file of the UI, outside the backend, that paints.
fn painting() -> BTreeSet<String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut found = BTreeSet::new();
    for dir in SCANNED {
        for (path, source) in scan::sources(&root, dir) {
            if !is_backend(&path) && scan::paints(&source) {
                found.insert(path);
            }
        }
    }
    found
}

#[test]
fn nothing_paints_outside_zui_but_what_is_left_to_migrate() {
    let painting = painting();
    let listed: BTreeSet<String> = allowlist::LEFT
        .iter()
        .map(|(path, _)| (*path).to_string())
        .collect();
    let unlisted: Vec<&String> = painting.difference(&listed).collect();
    assert!(
        unlisted.is_empty(),
        "these files paint outside zui; draw them through a zui component: {unlisted:#?}"
    );
    let migrated: Vec<&String> = listed.difference(&painting).collect();
    assert!(
        migrated.is_empty(),
        "these files no longer paint; take them off the allowlist: {migrated:#?}"
    );
}

#[test]
fn every_allowlisted_file_names_the_batch_that_moves_it() {
    for (path, batch) in allowlist::LEFT {
        assert!((4..=11).contains(batch), "{path}: batch {batch}");
    }
    let mut paths: Vec<&str> = allowlist::LEFT.iter().map(|(path, _)| *path).collect();
    let count = paths.len();
    paths.sort_unstable();
    paths.dedup();
    assert_eq!(paths.len(), count, "a file is listed twice");
}

#[test]
fn the_scan_finds_painting_calls_and_skips_tests_and_lookalikes() {
    assert!(scan::paints("    fill(&mut out, 0.0, 0.0, w, h, ink);"));
    assert!(scan::paints("text.write(&mut out.over, &label, at);"));
    assert!(scan::paints("frame.render_widget(block, area);"));
    assert!(scan::paints("    buffer.set_style(area, lit);"));
    assert!(scan::paints("frame.buffer_mut().set_style(cells, lit);"));
    assert!(!scan::paints("cell_lines::ground(buffer, area, lit);"));
    assert!(scan::paints("    shapes::stamp(out, atlas, key);"));
    assert!(!scan::paints("Declarations::new().fill(COLOR_ACCENT)"));
    assert!(!scan::paints("pen.fill(outline);"));
    assert!(!scan::paints("fn prefill(x: u8) {}"));
    assert!(!scan::paints("// fill( in a comment"));
    let tested =
        "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn b() { fill(o, 0.0, 0.0, 1.0, 1.0, c); }\n}\n";
    assert!(!scan::paints(tested));
}

#[test]
fn the_scan_reads_past_a_file_of_tests_and_finds_widget_renders() {
    let declared = "#[cfg(test)]\nmod tests;\n\nfn a() { buffer.set_line(0, 0, &l, 4); }\n";
    assert!(scan::paints(declared));
    assert!(scan::paints("use ratatui::widgets::{Paragraph, Widget};"));
    assert!(scan::paints("    widgets::{Scrollbar, StatefulWidget},"));
    assert!(!scan::paints("struct WidgetId(u8);"));
    assert!(!scan::paints("// a Widget in a comment"));
}
