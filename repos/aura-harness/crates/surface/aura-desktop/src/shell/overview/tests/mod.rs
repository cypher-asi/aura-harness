//! The overview, end to end: three desktops in a window drawn offscreen.

// Pixel positions in the window become indexes into its pixels.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

mod golden;
mod hits;
mod picture;
mod switching;
mod zoom;

use super::super::keys::Press;
use super::super::tests::{stage, Stage};
use super::layout::Spot;
use super::ZOOM_MOTION;
use crate::geom::{Point, Rectangle};
use crate::tab_bar::Hit;
use aura_ui::events::{AgentSummary, UiCommand};
use std::time::Duration;
use winit::event::MouseButton;
use winit::keyboard::{ModifiersState, NamedKey};

/// Long enough for the zoom, and a glide, to finish and the frame after
/// to be drawn.
const SETTLE: Duration = ZOOM_MOTION
    .duration
    .saturating_add(Duration::from_millis(50));

fn agent(id: &str, name: &str) -> AgentSummary {
    AgentSummary {
        id: id.into(),
        name: name.into(),
        zns_id: format!("0://{name}"),
        ..AgentSummary::default()
    }
}

/// A window with three desktops, the first in front, and nothing asked
/// of the session left unread.
fn three_desktops() -> Stage {
    let mut stage = stage();
    stage.seed(false);
    let mut agents = vec![agent("a1", "agent01")];
    for (id, name) in [("a2", "agent02"), ("a3", "agent03")] {
        stage.key(
            ModifiersState::CONTROL | ModifiersState::SHIFT,
            Press::typing("T"),
        );
        stage.pick_folder();
        agents.push(agent(id, name));
        stage.shell.commands([
            UiCommand::SetActiveAgent(id.into()),
            UiCommand::SetAgents(agents.clone()),
            UiCommand::SetActiveAgent(id.into()),
        ]);
    }
    assert_eq!(stage.shell.tabs.len(), 3);
    stage.key(ModifiersState::ALT, Press::typing("1"));
    stage.shell.frame(stage.now);
    let _ = stage.asked();
    stage
}

impl Stage {
    /// Frames a display would show over `time`, at 60 a second.
    fn frames_for(&mut self, time: Duration) {
        let frame = Duration::from_millis(16);
        let mut left = time;
        while !left.is_zero() {
            let step = frame.min(left);
            left -= step;
            self.now += step;
            self.shell.advance(self.now);
            self.shell.frame(self.now);
        }
    }

    /// Open the overview with its box and let it settle.
    fn open_overview(&mut self) {
        self.click(Hit::Overview, MouseButton::Left);
        assert!(self.shell.overview.is_open());
        self.frames_for(SETTLE);
    }

    fn slot(&self, index: usize) -> Rectangle {
        self.shell.overview.row.slots[index]
    }

    /// Press and let go of the left button at `at`, under the tab bar.
    fn click_at(&mut self, at: Point) {
        self.shell.pointer_moved(at);
        self.shell.button(MouseButton::Left, true, self.now);
        self.shell.button(MouseButton::Left, false, self.now);
        self.shell.frame(self.now);
    }

    fn press_key(&mut self, key: NamedKey) {
        self.key(ModifiersState::empty(), Press::of(key));
        self.shell.frame(self.now);
    }

    fn front(&self) -> usize {
        self.shell.tabs.front_index()
    }
}

fn middle(rect: Rectangle) -> Point {
    Point::new(rect.center_x(), rect.center_y())
}

#[test]
fn the_box_opens_the_overview_and_closes_it_again() {
    let mut stage = three_desktops();
    assert!(!stage.shell.overview.shown());
    stage.open_overview();
    assert!(stage.shell.overview.is_at_rest_open(stage.now));
    assert_eq!(stage.shell.overview.row.slots.len(), 3);
    assert!(
        !stage.shell.dirty(),
        "an overview at rest asks for no frames"
    );

    stage.click(Hit::Overview, MouseButton::Left);
    assert!(!stage.shell.overview.is_open(), "closing");
    assert!(
        stage.shell.overview.shown(),
        "still on screen as it zooms in"
    );
    stage.frames_for(SETTLE);
    assert!(!stage.shell.overview.shown());
    assert_eq!(stage.front(), 0, "the desktop it opened on");
}

#[test]
fn escape_and_enter_close_the_overview() {
    let mut stage = three_desktops();
    for key in [NamedKey::Escape, NamedKey::Enter] {
        stage.open_overview();
        stage.press_key(key);
        assert!(!stage.shell.overview.is_open(), "{key:?}");
        stage.frames_for(SETTLE);
        assert!(!stage.shell.overview.shown(), "{key:?}");
    }
}

#[test]
fn opening_asks_nothing_of_the_session() {
    let mut stage = three_desktops();
    stage.open_overview();
    stage.frames_for(Duration::from_secs(2));
    assert!(stage.asked().is_empty(), "{:?}", stage.asked());
}

#[test]
fn keys_go_to_the_overview_not_the_desktop_behind_it() {
    let mut stage = three_desktops();
    stage.open_overview();
    stage.type_text("hidden");
    stage.press_key(NamedKey::Escape);
    stage.frames_for(SETTLE);
    assert!(!stage.shell.shown_text().contains("hidden"));
}

#[test]
fn the_plus_card_closes_the_overview_and_asks_for_a_folder() {
    let mut stage = three_desktops();
    stage.open_overview();
    let card = stage.shell.overview.row.new;
    assert_eq!(stage.shell.overview.row.hit(middle(card)), Some(Spot::New));
    stage.click_at(middle(card));
    assert!(!stage.shell.overview.is_open());
    assert!(stage.shell.tabs.front().tui.folder_picker().is_some());
}
