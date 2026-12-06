//! How wide a menu is, the blank around its words, and what happens on a
//! screen too narrow for it.

use super::*;
use look::{MARK_GAP, MIN_WIDTH, PAD, TIGHT_PAD};

fn channel_menu() -> Vec<MenuRow> {
    vec![
        MenuRow::new("Edit channel"),
        MenuRow::submenu("Move to group"),
        MenuRow::new("Archive channel"),
    ]
}

/// The text of each line of `rows` drawn as `place_menu` places them at
/// `anchor` on `screen`, and the box.
fn placed(rows: &[MenuRow], anchor: Position, screen: Rect) -> (Vec<String>, Rect) {
    let area = place_menu(anchor, screen, rows);
    let inner = usize::from(area.width - 2);
    let lines = menu_lines(rows, inner, (0, false), &Theme::cyber());
    (lines.iter().map(text).collect(), area)
}

fn blanks(n: usize) -> String {
    " ".repeat(n)
}

#[test]
fn a_menu_of_short_labels_is_the_least_width_with_padding_each_side() {
    let rows = channel_menu();
    let (texts, area) = placed(&rows, Position::new(10, 5), screen());
    assert_eq!(usize::from(area.width), MIN_WIDTH + 2, "{area:?}");
    for (line, row) in texts.iter().zip(&rows) {
        assert_eq!(line.width(), MIN_WIDTH, "every row is the inside: {line:?}");
        let words = format!("{}{}", blanks(PAD), row.label);
        assert!(line.starts_with(&words), "{line:?}");
        assert!(line.ends_with(&blanks(PAD)), "{line:?}");
    }
}

#[test]
fn a_submenu_mark_stands_apart_from_its_label() {
    let (texts, _) = placed(&channel_menu(), Position::new(10, 5), screen());
    let line = &texts[1];
    assert!(line.ends_with(&format!("›{}", blanks(PAD))), "{line:?}");
    let label_end = line.find("Move to group").unwrap() + "Move to group".len();
    let mark = line.find('›').unwrap();
    let gap = &line[label_end..mark];
    assert!(gap.len() >= MARK_GAP, "{line:?}");
    assert!(gap.chars().all(|c| c == ' '), "{line:?}");
}

#[test]
fn a_long_label_widens_the_menu_and_keeps_its_padding() {
    let label = "Move to the workspace on the right";
    let rows = vec![MenuRow::new(label), MenuRow::submenu("Open in")];
    let (texts, area) = placed(&rows, Position::new(0, 0), screen());
    assert_eq!(usize::from(area.width), label.width() + 2 * PAD + 2);
    assert_eq!(texts[0], format!("{}{label}{}", blanks(PAD), blanks(PAD)));
}

#[test]
fn no_label_is_cut_on_a_normal_screen() {
    let menus = [
        channel_menu(),
        rows(&["Add agent", "Project info", "Collapse", "Remove project"]),
        vec![
            MenuRow::with_detail("Workspace 1", "  notes / cc"),
            MenuRow::with_detail("Run on this machine", "  current"),
            MenuRow::submenu("Move to workspace"),
        ],
    ];
    for rows in menus {
        for anchor in [Position::new(0, 0), Position::new(79, 23)] {
            let (texts, area) = placed(&rows, anchor, screen());
            assert!(texts.iter().all(|line| !line.contains('…')), "{texts:?}");
            assert!(area.width >= u16::try_from(MIN_WIDTH + 2).unwrap());
        }
    }
}

#[test]
fn a_narrow_screen_drops_to_the_tight_spacing_before_it_cuts() {
    // 19 columns at the comfortable spacing; the screen leaves 18.
    let rows = vec![MenuRow::new("Archive channel")];
    let narrow = Rect::new(0, 0, 20, 6);
    let (texts, area) = placed(&rows, Position::new(4, 0), narrow);
    assert_eq!(area.width, 20);
    let tight = blanks(TIGHT_PAD);
    assert!(texts[0].starts_with(&format!("{tight}Archive channel")));
    assert!(!texts[0].contains('…'), "{texts:?}");
    assert_eq!(texts[0].width(), 18);
}

#[test]
fn only_a_screen_too_narrow_for_the_label_cuts_it() {
    let rows = channel_menu();
    let narrow = Rect::new(0, 0, 14, 8);
    let (texts, area) = placed(&rows, Position::new(6, 1), narrow);
    assert_eq!((area.x, area.width), (0, 14), "fits the screen");
    for line in &texts {
        assert_eq!(line.width(), 12, "the inside: {line:?}");
        assert!(line.starts_with(&blanks(TIGHT_PAD)), "{line:?}");
    }
    assert_eq!(texts[2], " Archive c… ");
    assert_eq!(texts[1], " Move to… › ", "the mark is kept");
    assert_eq!(texts[0], " Edit chan… ");
}

#[test]
fn a_detail_is_cut_before_its_label() {
    let rows = vec![MenuRow::with_detail("Workspace 1", "  notes / cc")];
    let lines = menu_lines(&rows, 18, (0, false), &Theme::cyber());
    let spans: Vec<&str> = lines[0].spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(spans, [" Workspace 1", "  no… "]);
    let tighter = menu_lines(&rows, 15, (0, false), &Theme::cyber());
    assert_eq!(
        text(&tighter[0]),
        " Workspace 1   ",
        "a detail of just `…` goes"
    );
}

#[test]
fn menus_and_submenus_stay_on_screen_at_the_edges_and_in_tiny_screens() {
    let rows = channel_menu();
    let cases = [
        (screen(), Position::new(79, 23)),
        (screen(), Position::new(79, 0)),
        (screen(), Position::new(0, 23)),
        (screen(), Position::new(60, 12)),
        (Rect::new(0, 0, 10, 4), Position::new(9, 3)),
        (Rect::new(0, 0, 10, 4), Position::new(0, 0)),
        (Rect::new(5, 2, 30, 6), Position::new(34, 7)),
    ];
    for (screen, anchor) in cases {
        let area = place_menu(anchor, screen, &rows);
        assert_eq!(screen.intersection(area), area, "{screen:?} {anchor:?}");
        let submenu = place_submenu(area, row_y(area, 1), screen, &rows);
        assert_eq!(screen.intersection(submenu), submenu, "{screen:?}");
    }
}

#[test]
fn a_menu_draws_inside_a_tiny_terminal() {
    let theme = Theme::cyber();
    let rows = channel_menu();
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(10, 4)).unwrap();
    let screen = Rect::new(0, 0, 10, 4);
    let area = place_menu(Position::new(9, 3), screen, &rows);
    terminal
        .draw(|f| render_menu(f, area, &rows, (0, MenuHosting::default()), &theme))
        .unwrap();
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(0, 0)].symbol(), "╭");
    assert_eq!(buffer[(9, 3)].symbol(), "╯");
    let row: String = (1..9).map(|x| buffer[(x, 1)].symbol()).collect();
    assert_eq!(row, " Edit…  ");
}
