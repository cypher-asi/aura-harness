//! The row as drawn is hit where its layout hits: each desktop's
//! thumbnail and number, the `+` card, and nothing between.

use super::super::compose::Look;
use super::super::layout::Row;
use super::super::view;
use crate::geom::{Point, Rectangle, Size};
use crate::grid::{Metrics, Palette};
use crate::scene::Layers;
use aura_ui_terminal::Theme;

#[test]
fn the_drawn_row_is_hit_where_its_layout_hits() {
    let metrics = Metrics::new(14.0);
    let palette = Palette::from_theme(&Theme::by_name("cyber"));
    let area = Rectangle::new(Point::new(0.0, 34.0), Size::new(1320.0, 826.0));
    let row = Row::of(area, 3, 0.0, 26.0);
    let ids = [1, 2, 3];
    let look = Look {
        metrics,
        palette,
        area,
        ids: &ids,
        front: 0,
        open: 1.0,
        at: 0.0,
    };
    let node = view::row(&look, &row, None, &|_| false);
    let window = zui::Rect::new(0.0, 0.0, 1320.0, 860.0);
    let frame = crate::text::with(|text| {
        let mut out = Layers::default();
        crate::zui_paint::draw(&node, window, (&palette, &metrics), text, &mut out)
    });
    let mut points = Vec::new();
    for slot in &row.slots {
        points.push(Point::new(slot.center_x(), slot.center_y()));
        points.push(Point::new(slot.center_x(), slot.y + slot.height + 4.0));
        points.push(Point::new(slot.x - 2.0, slot.center_y()));
    }
    points.push(Point::new(row.new.center_x(), row.new.center_y()));
    points.push(Point::new(10.0, 10.0));
    for at in points {
        let drawn = frame.hit(zui::Point::new(at.x, at.y)).cloned();
        assert_eq!(drawn, row.hit(at).map(view::key), "at {at:?}");
    }
}
