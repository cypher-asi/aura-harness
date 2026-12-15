//! A hovered or selected entry shows its actions at its row's right end
//! and moves none of its text: its headline is cut to the same columns
//! at rest, where the actions' columns stay blank, so the cells left of
//! them hold the same symbols either way.

use super::*;

/// The symbols of row `y` of `rows` from column `from`, `len` of them.
fn columns(rows: &[String], y: usize, (from, len): (usize, usize)) -> String {
    rows[y].chars().skip(from).take(len).collect()
}

#[test]
fn hovering_a_long_message_moves_none_of_its_text() {
    let mut app = App::new();
    let long = "word ".repeat(40);
    app.process_command(queue_of(&[&long, "short one", "/compact"]));
    let still = rows(&mut app);
    for at in 0..3 {
        let area = app.queue_areas().rows[at].row;
        let actions = app.queue_areas().rows[at].row.width - 20;
        let (x, y) = (usize::from(area.x), usize::from(area.y));
        for row in [area.y, area.y + 1] {
            press(&mut app, MouseEventKind::Moved, (area.x + 2, row));
            let lit = rows(&mut app);
            assert!(lit[y].contains("Send Now"), "{:?}", lit[y]);
            for line in [y, y + 1] {
                let span = (x, usize::from(actions));
                assert_eq!(
                    columns(&still, line, span),
                    columns(&lit, line, span),
                    "entry {at}, pointer on its row {row}"
                );
            }
        }
        press(&mut app, MouseEventKind::Moved, (0, 0));
    }
}

#[test]
fn a_long_message_at_rest_leaves_its_actions_columns_blank() {
    let mut app = App::new();
    let long = "word ".repeat(40);
    app.process_command(queue_of(&[&long]));
    let still = rows(&mut app);
    let area = app.queue_areas().rows[0].row;
    let y = usize::from(area.y);
    let right = usize::from(area.right());
    let end = columns(&still, y, (right - 20, 19));
    assert!(end.trim().is_empty(), "{:?}", still[y]);
    assert!(still[y].contains('…'), "{:?}", still[y]);
}
