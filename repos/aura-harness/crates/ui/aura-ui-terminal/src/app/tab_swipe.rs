//! The accent of each panel's tab bar as it swipes from one tab to the
//! next ([`crate::animation::TabsAccent`]).
//!
//! A switch is noticed where the bar is drawn, from the tab it shows, so
//! a click, a key or the front end showing a tab all swipe the same way.
//! A bar that was not drawn the frame before, or whose tabs changed,
//! starts at rest on its shown tab instead: there is nothing on screen to
//! swipe from.

use super::{App, Pane, PaneTab};
use crate::animation::{AccentSpan, TabsAccent};
use std::time::Instant;

/// One panel's bar as last drawn.
#[derive(Debug)]
struct BarAccent {
    pane: Pane,
    /// Every tab of the bar, left to right: the tab-index space the accent
    /// is placed in
    tabs: Vec<PaneTab>,
    /// `None` while the bar shows none of its tabs
    swipe: Option<TabsAccent>,
    /// The frame it was last drawn on
    drawn: u64,
}

/// The accents of the panels' tab bars, and the clock they run on.
#[derive(Debug, Default)]
pub(crate) struct TabSwipes {
    /// Frames drawn so far
    frame: u64,
    /// The time of the frame being drawn
    now: Option<Instant>,
    /// The time the front end set for the next frames, in place of the
    /// system clock
    clock: Option<Instant>,
    /// Whether `clock` is held still for a test ([`App::hold_frame_time`]):
    /// time between frames stands still too
    held: bool,
    /// Swipes the next frame starts land at once ([`App::settle_tab_swipes`])
    settle_next: bool,
    /// Swipes this frame starts land at once
    settling: bool,
    bars: Vec<BarAccent>,
}

impl TabSwipes {
    fn now(&self) -> Instant {
        self.now.or(self.clock).unwrap_or_else(Instant::now)
    }

    /// Where the accent of `pane`'s bar of `tabs` is, `active` shown.
    fn accent(
        &mut self,
        pane: Pane,
        tabs: &[PaneTab],
        active: Option<PaneTab>,
    ) -> Option<AccentSpan> {
        let (frame, now) = (self.frame, self.now());
        let index = active.and_then(|active| tabs.iter().position(|&tab| tab == active));
        let Some(bar) = self.bars.iter_mut().find(|bar| bar.pane == pane) else {
            self.bars.push(BarAccent {
                pane,
                tabs: tabs.to_vec(),
                swipe: index.map(TabsAccent::rest),
                drawn: frame,
            });
            return index.map(AccentSpan::on);
        };
        let seen = bar.drawn + 1 >= frame && bar.tabs == tabs;
        bar.drawn = frame;
        match (index, bar.swipe.as_mut()) {
            (Some(index), Some(swipe)) if seen => {
                swipe.retarget(index, now);
                if self.settling {
                    swipe.settle();
                }
            }
            _ => {
                bar.tabs = tabs.to_vec();
                bar.swipe = index.map(TabsAccent::rest);
            }
        }
        bar.swipe.map(|swipe| swipe.span(now))
    }

    fn moving(&self) -> bool {
        let now = self.now();
        self.bars
            .iter()
            .filter(|bar| bar.drawn == self.frame)
            .filter_map(|bar| bar.swipe)
            .any(|swipe| swipe.moving(now))
    }
}

impl App {
    /// Start drawing a frame: the tab bars' accents are placed for its
    /// time.
    pub(crate) fn begin_tab_frame(&mut self) {
        let swipes = &mut self.tab_swipes;
        swipes.frame += 1;
        swipes.settling = std::mem::take(&mut swipes.settle_next);
        swipes.now = Some(swipes.clock.unwrap_or_else(Instant::now));
    }

    /// Where the accent of `pane`'s bar of `tabs` is this frame, with
    /// `active` shown: resting on it, or swiping to it from the tab shown
    /// before. `None` when the bar shows none of its tabs.
    pub(crate) fn tab_accent(
        &mut self,
        pane: Pane,
        tabs: &[PaneTab],
        active: Option<PaneTab>,
    ) -> Option<AccentSpan> {
        self.tab_swipes.accent(pane, tabs, active)
    }

    /// Whether a tab bar's accent is still swiping as of the last frame,
    /// so a front end keeps drawing frames until it rests.
    #[must_use]
    pub fn tabs_swiping(&self) -> bool {
        self.tab_swipes.moving()
    }

    /// The time of the frame being drawn, or of the last one: the clock
    /// the right column's slide runs on too.
    pub(crate) fn frame_now(&self) -> Instant {
        self.tab_swipes.now()
    }

    /// The time a frame drawn now would be at, for what a tick between
    /// frames checks is due: the system clock's, or the held clock's
    /// ([`Self::hold_frame_time`]). A clock the front end sets frame by
    /// frame is the last frame's time and says nothing of now.
    pub(crate) fn next_frame_time(&self) -> Instant {
        let swipes = &self.tab_swipes;
        swipes
            .clock
            .filter(|_| swipes.held)
            .unwrap_or_else(Instant::now)
    }

    /// The time of the input being handled: the system clock's now, or
    /// the held clock's ([`Self::hold_frame_time`]), so a test times its
    /// key presses and wheel notches on the clock it moves its frames by.
    /// Front ends never hold the clock: for them it is `Instant::now()`.
    pub(crate) fn input_now(&self) -> Instant {
        self.next_frame_time()
    }

    /// Hold the frame clock still, at the time set for it or else at the
    /// system clock's now: every frame drawn from here on is at that one
    /// time, and no time passes between them, however long the machine
    /// takes. For tests that compare frames; [`Self::set_frame_time`]
    /// moves the held clock.
    #[doc(hidden)]
    pub fn hold_frame_time(&mut self) {
        let swipes = &mut self.tab_swipes;
        swipes.clock.get_or_insert_with(Instant::now);
        swipes.held = true;
    }

    /// Run the tab bars' swipes on the front end's clock: each frame
    /// drawn from now on is taken to be at `now`. `None` goes back to the
    /// system clock.
    pub fn set_frame_time(&mut self, now: Option<Instant>) {
        self.tab_swipes.clock = now;
    }

    /// End every swipe, the accents resting on their tabs, and have a
    /// switch the next frame notices land at once: for tests that switch a
    /// tab and check the next frame rather than the motion.
    #[doc(hidden)]
    pub fn settle_tab_swipes(&mut self) {
        self.tab_swipes.settle_next = true;
        for swipe in self
            .tab_swipes
            .bars
            .iter_mut()
            .filter_map(|bar| bar.swipe.as_mut())
        {
            swipe.settle();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::ACCENT_SWIPE;
    use crate::app::{AgentsTab, ChatTab};
    use std::time::Duration;

    const TABS: [PaneTab; 3] = [
        PaneTab::Chat(ChatTab::Chat),
        PaneTab::Chat(ChatTab::Terminal),
        PaneTab::Chat(ChatTab::Graph),
    ];

    /// An app on a pinned clock, its chat bar drawn once on `TABS[0]`.
    fn drawn_once(t0: Instant) -> App {
        let mut app = App::new();
        app.set_frame_time(Some(t0));
        frame(&mut app, t0, 0);
        app
    }

    /// Draw a frame at `at` with the chat bar showing `TABS[shown]`.
    fn frame(app: &mut App, at: Instant, shown: usize) -> Option<AccentSpan> {
        app.set_frame_time(Some(at));
        app.begin_tab_frame();
        app.tab_accent(Pane::Chat, &TABS, Some(TABS[shown]))
    }

    #[test]
    fn a_bar_drawn_on_the_frame_before_swipes_to_the_new_tab() {
        let t0 = Instant::now();
        let mut app = drawn_once(t0);
        assert_eq!(frame(&mut app, t0, 1), Some(AccentSpan::on(0)), "starts");
        assert!(app.tabs_swiping());
        let midway = frame(&mut app, t0 + Duration::from_millis(50), 1).expect("lit");
        assert!(midway.start > 0.0 && midway.start < 1.0, "{midway:?}");
        assert_eq!(
            frame(&mut app, t0 + ACCENT_SWIPE, 1),
            Some(AccentSpan::on(1))
        );
        assert!(!app.tabs_swiping(), "at rest");
    }

    #[test]
    fn a_bar_not_drawn_the_frame_before_snaps() {
        let t0 = Instant::now();
        let mut app = drawn_once(t0);
        app.begin_tab_frame(); // A frame with the chat bar hidden.
        assert_eq!(frame(&mut app, t0, 2), Some(AccentSpan::on(2)));
        assert!(!app.tabs_swiping());
    }

    #[test]
    fn a_bar_whose_tabs_changed_snaps() {
        let t0 = Instant::now();
        let mut app = drawn_once(t0);
        app.begin_tab_frame();
        let fewer = &TABS[1..];
        let accent = app.tab_accent(Pane::Chat, fewer, Some(TABS[2]));
        assert_eq!(accent, Some(AccentSpan::on(1)));
        assert!(!app.tabs_swiping());
    }

    #[test]
    fn bars_swipe_on_their_own() {
        let t0 = Instant::now();
        let mut app = drawn_once(t0);
        let agents = [
            PaneTab::Agents(AgentsTab::Channels),
            PaneTab::Agents(AgentsTab::Roster),
        ];
        app.begin_tab_frame();
        app.tab_accent(Pane::Agents, &agents, Some(agents[1]));
        let chat = app.tab_accent(Pane::Chat, &TABS, Some(TABS[1]));
        assert_eq!(chat, Some(AccentSpan::on(0)), "the chat bar swipes");
        assert!(app.tabs_swiping());
        app.settle_tab_swipes();
        assert!(!app.tabs_swiping(), "settled");
        assert_eq!(frame(&mut app, t0, 1), Some(AccentSpan::on(1)));
    }

    #[test]
    fn a_switch_right_after_settling_lands_at_once() {
        let t0 = Instant::now();
        let mut app = drawn_once(t0);
        app.settle_tab_swipes();
        assert_eq!(frame(&mut app, t0, 2), Some(AccentSpan::on(2)));
        assert!(!app.tabs_swiping());
        let next = frame(&mut app, t0, 0);
        assert_eq!(
            next,
            Some(AccentSpan::on(2)),
            "the frame after swipes again"
        );
        assert!(app.tabs_swiping());
    }

    #[test]
    fn a_bar_showing_none_of_its_tabs_has_no_accent() {
        let t0 = Instant::now();
        let mut app = drawn_once(t0);
        app.begin_tab_frame();
        assert_eq!(app.tab_accent(Pane::Chat, &TABS, None), None);
        assert!(!app.tabs_swiping());
    }
}
