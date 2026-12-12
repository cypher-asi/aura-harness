use super::*;
use crate::chat::hits::SpotKind;
use aura_ui::design::{FOLD as TURN, FOLD_MOTION};
use aura_ui_terminal::view::chat::BlockRole;
use std::time::Duration;
use zui::motion::Transition;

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
        copies: Vec::new(),
        toggles: vec![0],
    }
}

fn painted(height: f32) -> Painted {
    Painted {
        layers: Layers::default(),
        height,
        spots: Vec::new(),
        starts: Vec::new(),
        chevron: None,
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
    let Place::Cells { column, face, .. } = arrow.place else {
        panic!("in cells: {arrow:?}");
    };
    assert_eq!((column, arrow.down), (6, true));
    assert_eq!(face, ChevronFace::Sketched);
    let carbon = format!(
        "  {} Explored a.rs",
        aura_ui::icon::Icon::FoldClosed.codepoint()
    );
    let arrow = arrow_of(&steps(1, &carbon)).expect("Carbon's arrow");
    let Place::Cells { face, .. } = arrow.place else {
        panic!("in cells: {arrow:?}");
    };
    assert_eq!((arrow.down, face), (false, ChevronFace::Carbon));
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

/// Rows `0..n` painted, 10 pixels each, row `i` reached as attachment
/// `first + i`.
fn spotted(n: usize, first: usize) -> Painted {
    let spots = (0..n)
        .map(|row| {
            #[allow(clippy::cast_precision_loss)]
            let y = row as f32 * 10.0;
            Spot {
                rect: [0.0, y, 100.0, y + 10.0],
                kind: SpotKind::Attachment { index: first + row },
            }
        })
        .collect();
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    let layers = rows(n as i32);
    #[allow(clippy::cast_precision_loss)]
    let height = n as f32 * 10.0;
    Painted {
        layers,
        height,
        spots,
        starts: Vec::new(),
        chevron: None,
    }
}

/// The row of block 7, painted as `painted` with its top at 100, that a
/// click `y` below its top reaches at `now`.
fn row_hit(folds: &Folds, painted: &Painted, y: f32, now: Instant) -> Option<usize> {
    let at = Point::new(50.0, 100.0 + y);
    match folds.hit((7, painted, 100.0), at, now)? {
        ChatHit::Attachment { block: 7, index } => Some(index),
        hit => panic!("not a row: {hit:?}"),
    }
}

#[test]
fn a_click_on_a_block_opening_reaches_only_the_rows_drawn_so_far() {
    let t0 = Instant::now();
    let mut folds = Folds::default();
    folds.start(&steps(7, "  ▾ Explored a.rs"), spotted(1, 100), t0);
    let open = spotted(4, 0);
    let part = t0 + TURN / 5;
    let cut = folds.height(7, open.height, part).round();
    assert!(cut > 20.0 && cut < 30.0, "{cut}");
    assert_eq!(row_hit(&folds, &open, 5.0, part), Some(0));
    assert_eq!(row_hit(&folds, &open, cut - 0.5, part), Some(2));
    assert_eq!(
        row_hit(&folds, &open, cut + 0.5, part),
        None,
        "not drawn yet"
    );
    let done = t0 + TURN;
    assert_eq!(
        row_hit(&folds, &open, cut + 0.5, done),
        Some(2),
        "drawn now"
    );
}

#[test]
fn a_click_on_a_block_closing_reaches_the_row_sliding_away_there() {
    let t0 = Instant::now();
    let mut folds = Folds::default();
    folds.start(&steps(7, "  ▸ Explored a.rs"), spotted(4, 100), t0);
    let shut = spotted(1, 0);
    let part = t0 + TURN / 5;
    let cut = folds.height(7, shut.height, part).round();
    assert!(cut > 20.0 && cut < 30.0, "{cut}");
    assert_eq!(
        row_hit(&folds, &shut, 5.0, part),
        Some(0),
        "the row that stays"
    );
    assert_eq!(row_hit(&folds, &shut, 15.0, part), Some(101), "a row going");
    assert_eq!(row_hit(&folds, &shut, cut - 0.5, part), Some(102));
    assert_eq!(row_hit(&folds, &shut, cut + 0.5, part), None, "cut away");
    let done = t0 + TURN;
    assert_eq!(row_hit(&folds, &shut, 15.0, done), None, "shut");
    assert_eq!(row_hit(&folds, &shut, 5.0, done), Some(0));
}

#[test]
fn a_click_on_a_fold_turned_back_midway_reaches_the_rows_drawn_there() {
    let t0 = Instant::now();
    let mut folds = Folds::default();
    folds.start(&steps(7, "  ▾ Explored a.rs"), spotted(1, 100), t0);
    let part = t0 + TURN / 5;
    let reached = folds.height(7, 40.0, part).round();
    // Closed again before it was open: it was painted open.
    folds.start(&steps(7, "  ▸ Explored a.rs"), spotted(4, 200), part);
    let shut = spotted(1, 0);
    assert_eq!(folds.height(7, shut.height, part).round(), reached);
    assert_eq!(row_hit(&folds, &shut, 5.0, part), Some(0));
    assert_eq!(
        row_hit(&folds, &shut, 15.0, part),
        Some(201),
        "the open row"
    );
    assert_eq!(row_hit(&folds, &shut, reached + 0.5, part), None);
    assert_eq!(row_hit(&folds, &shut, 15.0, part + TURN), None, "shut");
}

#[test]
fn a_click_on_a_block_not_folding_reaches_its_own_rows() {
    let t0 = Instant::now();
    let mut folds = Folds::default();
    folds.start(&steps(8, "  ▸ Explored a.rs"), spotted(4, 100), t0);
    let other = spotted(3, 0);
    assert_eq!(row_hit(&folds, &other, 25.0, t0 + TURN / 2), Some(2));
}

#[test]
fn a_group_opens_and_closes_with_the_one_fold_motion() {
    let t0 = Instant::now();
    let just_before = t0 + aura_ui::design::FOLD - Duration::from_millis(1);
    let done = t0 + aura_ui::design::FOLD;
    for (row, from, to) in [
        ("  ▾ Explored a.rs", 10.0, 40.0),
        ("  ▸ Explored a.rs", 40.0, 10.0),
    ] {
        let mut folds = Folds::default();
        folds.start(&steps(7, row), painted(from), t0);
        let third = t0 + aura_ui::design::FOLD / 3;
        let fold = folds.current(7, third).expect("under way");
        assert!(
            (fold.height(to, third) - Transition::new(from, to, t0, FOLD_MOTION).value(third))
                .abs()
                < 1e-4
        );
        assert!(folds.active(just_before), "{row}: still moving");
        assert!(!folds.active(done), "{row}: done at FOLD");
        assert!((folds.height(7, to, done) - to).abs() < f32::EPSILON);
    }
}

/// Block `id`: element `element` is its pixel-drawn chevron, open or not.
fn drawn_block(id: u64, element: Element) -> ChatBlock {
    let header = Element::Header {
        sender: "ENG19".into(),
        at_ms: None,
        user: false,
        link: None,
    };
    ChatBlock {
        id,
        revision: 1,
        role: BlockRole::Agent,
        elements: vec![header, element],
        links: Vec::new(),
        copies: Vec::new(),
        toggles: Vec::new(),
    }
}

fn inbox(open: bool) -> ChatBlock {
    drawn_block(
        7,
        Element::Inbox {
            open,
            spans: Vec::new(),
        },
    )
}

#[test]
fn an_inbox_message_and_a_plan_card_have_a_drawn_arrow_that_follows_open() {
    use aura_ui_terminal::components::{PlanCard, PlanCardState};
    let card = |open| PlanCard {
        title: "Shard the store".into(),
        state: PlanCardState::Created,
        overview: String::new(),
        todos: Vec::new(),
        open,
    };
    for open in [false, true] {
        let drawn = |element| Some(drawn(element, open));
        assert_eq!(arrow_of(&inbox(open)), drawn(1), "inbox, open {open}");
        let plan = drawn_block(8, Element::PlanCard(card(open)));
        assert_eq!(arrow_of(&plan), drawn(1), "plan card, open {open}");
    }
}

#[test]
fn an_inbox_chevron_turns_on_the_fold_motion_and_ends_down() {
    let t0 = Instant::now();
    let motion = Transition::new(0.0, 90.0, t0, FOLD_MOTION);
    let mut folds = Folds::default();
    folds.start(&inbox(true), painted(10.0), t0);
    let fold = folds.current(7, t0).expect("under way");
    assert_eq!(fold.arrow.map(|arrow| arrow.place), Some(Place::Drawn));
    assert!(fold.degrees(t0).abs() < f32::EPSILON, "it starts right");
    let third = t0 + TURN / 3;
    let degrees = fold.degrees(third);
    assert!((degrees - motion.value(third)).abs() < 1e-4);
    assert!(degrees > 0.0 && degrees < 90.0, "part way: {degrees}");
    let done = t0 + TURN;
    assert!((fold.degrees(done) - 90.0).abs() < f32::EPSILON);
    assert!(!folds.active(done), "over at FOLD");
}

#[test]
fn an_inbox_chevron_closed_mid_turn_turns_back_from_where_it_is() {
    let t0 = Instant::now();
    let mut folds = Folds::default();
    folds.start(&inbox(true), painted(10.0), t0);
    let third = t0 + TURN / 3;
    let reached = folds.current(7, third).unwrap().degrees(third);
    folds.start(&inbox(false), painted(40.0), third);
    let fold = folds.current(7, third).expect("under way again");
    assert!((fold.degrees(third) - reached).abs() < 1e-4, "no jump");
    let later = third + TURN / 3;
    let back = fold.degrees(later);
    assert!(back < reached && back > 0.0, "on its way back: {back}");
    assert!(
        fold.degrees(third + TURN).abs() < f32::EPSILON,
        "right again"
    );
    assert!(!folds.active(third + TURN));
}
