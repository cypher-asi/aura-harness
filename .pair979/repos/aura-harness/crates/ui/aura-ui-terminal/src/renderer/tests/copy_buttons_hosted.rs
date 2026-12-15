//! The copy buttons on INFO's headings where the front end paints the
//! side panels itself, as the desktop app does: the grid's rows under a
//! hosted panel are left blank, and the buttons must still take the
//! click, copy and show the check.

use super::copy_buttons::{click, info_button};
use super::*;
use crate::app::InfoSection;
use crate::components::{CopyButton, CopyVariant};
use crate::design::ButtonSize;
use ratatui::layout::Rect;

/// INFO of a channel whose project has a folder, drawn once with the
/// side panels and icons left to the front end.
fn hosted_info() -> crate::App {
    let mut app = super::channels::channel_info_app(Some(crate::events::ChannelProjectView {
        id: "p1".to_string(),
        name: "zodeproj".to_string(),
        folder: "/src/zodeproj".to_string(),
        github: None,
    }));
    app.set_host_panels(true);
    app.set_host_icons(true);
    render_buffer(&mut app, 140);
    app
}

/// What the front end paints over `area`: the hosted view holding it,
/// drawn as the front end draws it.
fn painted(app: &crate::App, area: Rect) -> String {
    let view = app
        .pane_views()
        .iter()
        .find(|view| view.rows.intersection(area) == area)
        .expect("a hosted view holds the button");
    let (buffer, _) = view.draw(140, &test_theme());
    let y = area.y - view.rows.y;
    (area.x..area.right())
        .map(|x| buffer[(x, y)].symbol())
        .collect()
}

/// The INFO copy button as a front end that draws icons writes it.
fn button_text(copied: bool) -> String {
    CopyButton::new(CopyVariant::IconOnly, ButtonSize::Small)
        .with_copied(copied)
        .text(true)
}

#[test]
fn a_hosted_headings_copy_button_copies_without_folding() {
    let mut app = hosted_info();
    let button = info_button(&app, InfoSection::Channel);
    click(&mut app, (button.x + 1, button.y));
    assert!(
        app.channel_info_open(InfoSection::Channel),
        "the heading under the button does not fold"
    );
    assert!(app.copy_pending(), "the click asked for a copy");
    let buffer = render_buffer(&mut app, 140);
    assert_eq!(app.take_copy_text(&buffer).as_deref(), Some("#zode"));

    let project = info_button(&app, InfoSection::Project);
    click(&mut app, (project.x + 1, project.y));
    assert!(app.channel_info_open(InfoSection::Project));
    let buffer = render_buffer(&mut app, 140);
    assert_eq!(
        app.take_copy_text(&buffer).as_deref(),
        Some("/src/zodeproj")
    );
}

#[test]
fn a_click_on_a_hosted_headings_label_still_folds_it() {
    let mut app = hosted_info();
    let button = info_button(&app, InfoSection::Channel);
    let view = app
        .pane_views()
        .iter()
        .find(|view| view.rows.intersection(button) == button)
        .expect("INFO is hosted");
    // The label starts a few columns into the row, left of the button.
    let label = view.rows.x + 4;
    assert!(label + 2 < button.x);
    click(&mut app, (label, button.y));
    assert!(!app.channel_info_open(InfoSection::Channel), "it folded");
    assert!(!app.copy_pending(), "nothing copied");
}

#[test]
fn a_hosted_copy_button_shows_the_check_then_reverts() {
    let mut app = hosted_info();
    let button = info_button(&app, InfoSection::Channel);
    assert_eq!(painted(&app, button), button_text(false));
    click(&mut app, (button.x + 1, button.y));
    render_buffer(&mut app, 140);
    assert_eq!(painted(&app, button), button_text(true), "the check");
    app.age_copied(crate::design::COPIED_FLASH);
    app.tick();
    render_buffer(&mut app, 140);
    assert_eq!(painted(&app, button), button_text(false), "reverted");
    assert_eq!(info_button(&app, InfoSection::Channel), button);
}

#[test]
fn a_hosted_copy_button_drawn_over_gives_up_the_click() {
    let mut app = hosted_info();
    let button = info_button(&app, InfoSection::Channel);
    let mut buffer = render_buffer(&mut app, 140);
    buffer.set_string(button.x, button.y, "menu", ratatui::style::Style::default());
    app.drop_covered_copy_buttons(&buffer);
    assert!(app.copy_spots().iter().all(|spot| spot.area != button));
    click(&mut app, (button.x + 1, button.y));
    assert!(!app.copy_pending(), "nothing copied under the menu");
}
