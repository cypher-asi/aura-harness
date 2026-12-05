//! INFO's link to the project's repo on GitHub: PROJECT's last line, the
//! repo's `owner/name` with an arrow at the row's right end in the copy
//! buttons' column. Both open the repo's page; the arrow lights as a
//! button and the link underlines under the pointer. A project without a
//! clean GitHub repo has no such row.

use super::channels::{channel_info_app, info_row};
use super::copy_buttons::{click, info_button};
use super::*;
use crate::app::InfoSection;
use crossterm::event::MouseEventKind;

const SLUG: &str = "zode-org/zodeproj";
const PAGE: &str = "https://github.com/zode-org/zodeproj";
const ARROW: &str = crate::Icon::Launch.fallback();

/// INFO of `#zode`, its project's repo on GitHub `github`, links held.
fn info_app(github: Option<&str>) -> crate::App {
    let mut app = channel_info_app(Some(crate::events::ChannelProjectView {
        id: "p1".to_string(),
        name: "zodeproj".to_string(),
        folder: "/src/zodeproj".to_string(),
        github: github.map(str::to_string),
    }));
    app.hold_opened_links();
    app
}

/// The row of the repo link and the columns of its text and its arrow.
fn repo_cells(buffer: &ratatui::buffer::Buffer) -> (u16, u16, u16) {
    let row = row_of(buffer, SLUG);
    let (link, _) = find_cell(buffer, row, SLUG).unwrap();
    let (arrow, _) = find_cell(buffer, row, ARROW).expect("an arrow on the repo's row");
    (row, link, arrow)
}

#[test]
fn the_repo_shows_under_the_project_with_an_arrow_in_the_copy_buttons_column() {
    let mut app = info_app(Some(SLUG));
    let rows = render_rows(&mut app, 140);
    let project = info_row(&rows, "/src/zodeproj");
    assert_eq!(info_row(&rows, SLUG), project + 1, "{}", rows.join("\n"));
    let buffer = render_buffer(&mut app, 140);
    let (_, _, arrow) = repo_cells(&buffer);
    let copy = info_button(&app, InfoSection::Project);
    let copy_glyph = (copy.x..copy.right())
        .find(|&x| buffer[(x, copy.y)].symbol() == "⧉")
        .expect("the copy icon");
    assert_eq!(arrow, copy_glyph, "the arrow sits under the copy icon");
}

#[test]
fn the_arrow_lights_as_a_button_and_the_link_underlines_under_the_pointer() {
    let mut app = info_app(Some(SLUG));
    let (row, link, arrow) = repo_cells(&render_buffer(&mut app, 140));

    mouse_at(&mut app, MouseEventKind::Moved, (arrow, row));
    assert!(app.hovers_link(), "a hand over the arrow");
    let buffer = render_buffer(&mut app, 140);
    let (_, style) = find_cell(&buffer, row, ARROW).unwrap();
    assert_eq!(style.bg, Some(test_theme().colors.surface_hover));
    let (_, style) = find_cell(&buffer, row, SLUG).unwrap();
    assert!(!style.add_modifier.contains(Modifier::UNDERLINED));

    mouse_at(&mut app, MouseEventKind::Moved, (link + 2, row));
    assert!(app.hovers_link(), "a hand over the link");
    let buffer = render_buffer(&mut app, 140);
    let (_, style) = find_cell(&buffer, row, SLUG).unwrap();
    assert!(style.add_modifier.contains(Modifier::UNDERLINED));
    let (_, style) = find_cell(&buffer, row, ARROW).unwrap();
    assert_ne!(style.bg, Some(test_theme().colors.surface_hover));
}

#[test]
fn a_click_on_the_link_or_the_arrow_opens_the_repo_and_folds_nothing() {
    let mut app = info_app(Some(SLUG));
    let (row, link, arrow) = repo_cells(&render_buffer(&mut app, 140));
    click(&mut app, (link, row));
    assert_eq!(app.opened_links(), [PAGE.to_string()]);
    render_buffer(&mut app, 140);
    click(&mut app, (arrow, row));
    assert_eq!(app.opened_links(), [PAGE.to_string(), PAGE.to_string()]);
    assert!(app.channel_info_open(InfoSection::Project), "PROJECT open");
}

#[test]
fn no_repo_row_without_a_clean_github_repo() {
    for github in [None, Some(""), Some("../r"), Some("o/r/x"), Some("o r/x")] {
        let mut app = info_app(github);
        let rows = render_rows(&mut app, 140);
        let screen = rows.join("\n");
        assert!(!screen.contains(ARROW), "{github:?}:\n{screen}");
        let project = info_row(&rows, "/src/zodeproj");
        assert!(
            rows[project + 1].contains("AGENTS RUN"),
            "{github:?}:\n{screen}"
        );
    }
    let mut app = channel_info_app(None);
    let screen = render_rows(&mut app, 140).join("\n");
    assert!(!screen.contains(ARROW), "{screen}");
}

#[test]
fn a_folded_project_hides_the_repo_row() {
    let mut app = info_app(Some(SLUG));
    app.toggle_channel_info(InfoSection::Project);
    let screen = render_rows(&mut app, 140).join("\n");
    assert!(!screen.contains(SLUG), "{screen}");
    assert!(!screen.contains(ARROW), "{screen}");
}
