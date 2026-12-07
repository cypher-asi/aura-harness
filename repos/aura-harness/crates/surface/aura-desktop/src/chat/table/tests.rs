use crate::chat::hits::{Spot, SpotKind};
use crate::chat::tests::{hosted_at, paint};
use crate::chat::ChatPainter;
use crate::grid::Metrics;
use aura_ui_terminal::view::chat::Element;
use aura_ui_terminal::{App, Message, MessageRole};

fn cell_spots(spots: &[Spot], element: usize) -> Vec<&Spot> {
    let mut parts: Vec<_> = spots
        .iter()
        .filter_map(|spot| {
            let (e, part) = spot.kind.text_part()?;
            (e == element).then_some((part, spot))
        })
        .collect();
    parts.sort_by_key(|&(part, _)| part);
    parts
        .into_iter()
        .enumerate()
        .map(|(index, (part, spot))| {
            assert_eq!(part, index, "zero-based row-major part");
            spot
        })
        .collect()
}

fn check_columns(spots: &[&Spot], left: f32, right: f32) {
    for (part, spot) in spots.iter().enumerate() {
        let [x, y, end, bottom] = spot.rect;
        assert!(
            left - 1.0 <= x && x < end && end <= right + 1.0,
            "cell {part} outside pane: {:?}",
            spot.rect
        );
        assert!(
            (x - spots[part % 2].rect[0]).abs() <= 1.0,
            "column alignment for cell {part}"
        );
        if part % 2 == 0 {
            let other = spots[part + 1].rect;
            assert!(
                end <= other[0] && (y - other[1]).abs() <= 1.0,
                "overlapping or staggered cells at part {part}"
            );
        }
        if let Some(next) = spots.get(part + 2) {
            assert!(bottom <= next.rect[1], "next row overlaps cell {part}");
        }
    }
}

/// Check the cells and return the visual line counts of the description and token.
fn painted_lines(
    app: &mut App,
    painter: &mut ChatPainter,
    cells: &[&str; 6],
    width: u16,
) -> [usize; 2] {
    hosted_at(app, (width, 80));
    paint(app, painter);
    let view = app.chat_view().unwrap();
    let block = view.doc.blocks.last().expect("the reply");
    let element = block
        .elements
        .iter()
        .position(|e| matches!(e, Element::Table(_)))
        .expect("the table");
    let (_, spots) = painter
        .painted_spots()
        .into_iter()
        .find(|(id, _)| *id == block.id)
        .expect("painted reply");
    let parts = cell_spots(spots, element);
    assert_eq!(
        parts.len(),
        cells.len(),
        "only cells, no divider at {width}"
    );
    let px = Metrics::new(14.0).cell.width;
    check_columns(
        &parts,
        f32::from(view.text.x) * px,
        f32::from(view.text.right()) * px,
    );
    let counts = std::array::from_fn::<_, 6, _>(|part| {
        let spot = parts[part];
        let SpotKind::Text { layout, .. } = &spot.kind else {
            panic!("expected laid-out cell {part}")
        };
        assert_eq!(layout.text, cells[part], "cell {part} at {width}");
        assert!(
            layout.width <= spot.rect[2] - spot.rect[0] + 1.0,
            "cell {part} overflows at {width}"
        );
        assert_eq!(
            layout.glyphs.last().expect("final glyph").end,
            cells[part].len(),
            "truncated cell {part} at {width}"
        );
        layout.lines.len()
    });
    [counts[3], counts[5]]
}

#[test]
fn table_cells_keep_their_parts_and_wrap_inside_their_columns() {
    let description =
        "The directory where the application stores its local configuration files. ".repeat(3);
    let token = "0123456789abcdef".repeat(10);
    let cells = [
        "Environment variable",
        "Value",
        "CONFIG_DIR",
        description.trim_end(),
        "ACCESS_TOKEN",
        &token,
    ];
    let markdown = format!(
        "| {} | {} |\n| --- | --- |\n| {} | {} |\n| {} | {} |",
        cells[0], cells[1], cells[2], cells[3], cells[4], cells[5]
    );
    let mut app = App::new();
    app.add_message(Message::new(MessageRole::Assistant, &markdown));
    let mut painter = ChatPainter::default();
    let wide = painted_lines(&mut app, &mut painter, &cells, 120);
    let narrow = painted_lines(&mut app, &mut painter, &cells, 70);
    for ((value, wide), narrow) in ["description", "token"].into_iter().zip(wide).zip(narrow) {
        assert!(wide > 1, "{value} should wrap even in the wide pane");
        assert!(
            narrow > wide,
            "{value} should gain lines on resize: {wide} to {narrow}"
        );
    }
}
