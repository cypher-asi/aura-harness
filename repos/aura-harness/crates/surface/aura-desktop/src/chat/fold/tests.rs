use super::*;
use aura_ui_terminal::view::chat::BlockRole;
use std::time::Duration;

/// Rows `0..n` of a block, each a quad 10 pixels tall, 100 wide.
fn rows(n: i32) -> Layers {
    let quads = (0..n)
        .filter_map(|row| {
            #[allow(clippy::cast_precision_loss)]
            let y = row as f32 * 10.0;
            Quad::solid(0.0, y, 100.0, y + 10.0, [255, 255, 255, 255])
        })
        .collect();
    Layers {
        under: quads,
        over: Vec::new(),
    }
}

/// Each quad's top and height.
fn spans(layers: &Layers) -> Vec<(i32, u32)> {
    layers.under.iter().map(|quad| (quad.y, quad.h)).collect()
}

fn steps(id: u64, row: &str) -> ChatBlock {
    ChatBlock {
        id,
        revision: 1,
        role: BlockRole::Rows,
        elements: vec![Element::Mono(vec![Line::from(row.to_string())])],
        links: Vec::new(),
    }
}

fn painted(height: f32) -> Painted {
    Painted {
        layers: Layers::default(),
        height,
        spots: Vec::new(),
        starts: Vec::new(),
    }
}

#[test]
fn opening_shows_the_new_rows_down_to_the_height_reached() {
    let (now, before) = (rows(4), rows(1));
    let shown = Shown {
        now: (&now, 40.0),
        before: &before,
        height: 25.0,
        skip: None,
    };
    let mut out = Layers::default();
    shown.draw(100, &mut out);
    assert_eq!(spans(&out), [(100, 10), (110, 10), (120, 5)]);
}

#[test]
fn closing_keeps_the_rows_going_in_the_gap_under_the_rows_that_stay() {
    let (now, before) = (rows(1), rows(4));
    let shown = Shown {
        now: (&now, 10.0),
        before: &before,
        height: 25.0,
        skip: None,
    };
    let mut out = Layers::default();
    shown.draw(0, &mut out);
    assert_eq!(spans(&out), [(0, 10), (10, 10), (20, 5)]);
}

#[test]
fn the_arrows_cell_is_left_to_the_turning_chevron() {
    let mut now = rows(2);
    now.under
        .extend(Quad::solid(20.0, 0.0, 30.0, 10.0, [1, 2, 3, 255]));
    let shown = Shown {
        now: (&now, 20.0),
        before: &Layers::default(),
        height: 20.0,
        skip: Some([20.0, 0.0, 30.0, 10.0]),
    };
    let mut out = Layers::default();
    shown.draw(0, &mut out);
    assert_eq!(spans(&out), [(0, 10), (10, 10)], "the row, not its arrow");
}

#[test]
fn the_arrow_is_found_on_the_first_row() {
    let arrow = arrow_of(&steps(1, "    3 ▾ Read main.rs")).expect("an arrow");
    assert_eq!((arrow.column, arrow.down), (6, true));
    assert_eq!(arrow.face, ChevronFace::Sketched);
    let carbon = format!(
        "  {} Explored a.rs",
        aura_ui::icon::Icon::FoldClosed.codepoint()
    );
    let arrow = arrow_of(&steps(1, &carbon)).expect("Carbon's arrow");
    assert_eq!((arrow.down, arrow.face), (false, ChevronFace::Carbon));
    assert_eq!(arrow_of(&steps(1, "  ⠋ Reading")), None);
}

#[test]
fn height_and_turn_ease_from_start_to_end_and_stay_there() {
    let t0 = Instant::now();
    let mut folds = Folds::default();
    folds.start(&steps(7, "  ▾ Explored a.rs"), painted(10.0), t0);
    let fold = folds.current(7, t0).expect("under way");
    assert_eq!((fold.height(40.0, t0), fold.degrees(t0)), (10.0, 0.0));
    let half = t0 + TURN / 2;
    let (height, degrees) = (fold.height(40.0, half), fold.degrees(half));
    assert!(height > 10.0 && height < 40.0, "{height}");
    assert!(degrees > 0.0 && degrees < 90.0, "{degrees}");
    assert!(folds.active(half));
    let done = t0 + TURN;
    assert!(!folds.active(done));
    assert_eq!(folds.height(7, 40.0, done), 40.0, "done: as painted");
    assert_eq!(folds.height(7, 40.0, done + Duration::from_secs(1)), 40.0);
    assert_eq!(folds.height(8, 33.0, half), 33.0, "only the block folding");
}

#[test]
fn a_fold_turned_back_midway_goes_on_from_where_it_was() {
    let t0 = Instant::now();
    let mut folds = Folds::default();
    folds.start(&steps(7, "  ▾ Explored a.rs"), painted(10.0), t0);
    let half = t0 + TURN / 2;
    let (height, degrees) = {
        let fold = folds.current(7, half).unwrap();
        (fold.height(40.0, half), fold.degrees(half))
    };
    // Closed again before it was open: it was painted open, 40 tall.
    folds.start(&steps(7, "  ▸ Explored a.rs"), painted(40.0), half);
    let fold = folds.current(7, half).unwrap();
    assert!((fold.height(10.0, half) - height).abs() < 0.01);
    assert!((fold.degrees(half) - degrees).abs() < 0.01);
    assert_eq!(fold.degrees.1, 0.0, "turning back to the right");
    assert_eq!(fold.height(10.0, half + TURN), 10.0);
}

#[test]
fn a_request_is_taken_once_and_a_fold_over_is_dropped() {
    let t0 = Instant::now();
    let mut folds = Folds::default();
    folds.request(7);
    assert!(folds.active(t0));
    assert_eq!(folds.take_request(t0), Some(7));
    assert_eq!(folds.take_request(t0), None);
    folds.start(&steps(7, "  ▾ Explored a.rs"), painted(10.0), t0);
    folds.take_request(t0 + TURN);
    assert!(folds.running.is_none());
}
