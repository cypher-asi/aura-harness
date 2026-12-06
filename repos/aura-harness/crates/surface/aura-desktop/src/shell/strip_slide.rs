//! The ATTACHED strip sliding up as the first attachment comes and back
//! down as the last one goes ([`crate::paint::StripPlace`]).
//!
//! The terminal UI draws the strip, or takes it away, in the frame the
//! attachment comes or goes in. Here that is told from the frame before:
//! the same window tab, agent or channel, chat tab and grid, the strip
//! drawn now and not then with nothing waiting then (an image pasted,
//! dropped, picked or attached), or drawn then and not now with nothing
//! waiting now (the last one removed, or sent). Anything else that shows
//! or hides it (another agent, a resize, a view opened over the chat
//! while attachments wait) shows the new layout at once, as does the
//! strip changing size while it moves.
//!
//! Invariants:
//! - A slide runs on the design system's fold motion ([`FOLD_MOTION`]),
//!   [`FOLD`] long and eased out, the same both ways, on the frame clock: the motion of the
//!   folds and of the input box's slide.
//! - The strip coming while it goes, or going while it comes, starts a
//!   new motion from where it is drawn, so nothing jumps.
//! - A slide past its [`FOLD`] is dropped before the frame is painted, so
//!   that frame is the plain one and nothing is left part way.
//! - A frame draws the strip or the chat under it, never both: the other
//!   comes from the last frame that drew it, the scene as painted when no
//!   slide had moved it, else the band the slide kept.
//!
//! [`FOLD`]: aura_ui::design::FOLD

use crate::paint::{Painter, StripBand, StripBands, StripPlace, View};
use crate::tab::Tab;
use aura_ui::design::FOLD_MOTION;
use aura_ui_terminal::ChatTab;
use std::time::Instant;
use zui::motion::Transition;

/// What a frame shows, to tell the strip coming or going from the frame
/// before.
#[derive(Debug)]
struct Seen {
    /// The window tab in front
    tab: u64,
    /// The agent or channel on screen
    agent: String,
    chat_tab: ChatTab,
    /// The grid's columns and rows
    grid: (u16, u16),
    /// Where the strip is painted; `None` when it is not drawn
    strip: Option<StripPlace>,
    /// Whether attachments wait in the input, the strip drawn or not
    waiting: bool,
}

/// The strip on its way up or down.
#[derive(Debug)]
struct Slide {
    motion: Transition<f32>,
    /// How far it was hidden when the motion started, 0 to 1
    from: f32,
    /// Where it goes: 0 in place, 1 slid away
    to: f32,
    place: StripPlace,
    /// The strip, from the last frame that drew it
    strip: Option<StripBand>,
    /// The chat under it, from the last frame without it
    under: Option<StripBand>,
}

impl Slide {
    /// How far the strip is hidden at `now`, 0 to 1.
    fn hidden(&self, now: Instant) -> f32 {
        self.from + (self.to - self.from) * self.motion.progress(now)
    }
}

/// What the last frame showed, and the strip's slide.
#[derive(Debug, Default)]
pub(super) struct StripSlides {
    last: Option<Seen>,
    slide: Option<Slide>,
}

impl StripSlides {
    /// Whether the strip is on the move at `now`, so frames are drawn.
    pub(super) fn sliding(&self, now: Instant) -> bool {
        self.slide
            .as_ref()
            .is_some_and(|slide| slide.motion.running(now))
    }

    /// How far the strip is hidden at `now`, while it slides.
    #[cfg(test)]
    pub(super) fn hidden(&self, now: Instant) -> Option<f32> {
        self.slide.as_ref().map(|slide| slide.hidden(now))
    }

    /// Before `view`, the frame of the window tab `front`, is painted
    /// over the last one, which `painter` still holds: start, turn back,
    /// carry on or end the slide.
    pub(super) fn before_paint(
        &mut self,
        view: &View<'_>,
        front: &Tab,
        painter: &Painter,
        now: Instant,
    ) {
        let tui = &front.tui;
        let last = self.last.take();
        let running = self.slide.take().filter(|slide| slide.motion.running(now));
        let mut agent = last
            .as_ref()
            .map(|last| last.agent.clone())
            .unwrap_or_default();
        tui.active_agent_id().clone_into(&mut agent);
        let seen = Seen {
            tab: front.id,
            agent,
            chat_tab: tui.chat_tab(),
            grid: (view.cols, view.rows),
            strip: tui
                .attached_strip()
                .and_then(|strip| StripPlace::of(view, strip)),
            waiting: tui.attached_count() > 0,
        };
        let same = last.filter(|last| {
            (last.tab, &last.agent, last.chat_tab, last.grid)
                == (seen.tab, &seen.agent, seen.chat_tab, seen.grid)
        });
        self.slide = same.and_then(|last| next(&last, &seen, running, painter, now));
        self.last = Some(seen);
    }

    /// After the frame is painted into `painter`: keep the band it drew,
    /// the strip or the chat under it, and slide the strip `now`'s share
    /// of the way.
    pub(super) fn after_paint(&mut self, painter: &mut Painter, now: Instant) {
        let (Some(slide), Some(last)) = (self.slide.as_mut(), self.last.as_ref()) else {
            return;
        };
        let shows = last.strip.is_some();
        let band = Some(painter.strip_band(&slide.place));
        if shows {
            slide.strip = band;
        } else {
            slide.under = band;
        }
        let bands = StripBands {
            strip: slide.strip.as_ref(),
            under: slide.under.as_ref(),
        };
        painter.slide_strip(&slide.place, shows, bands, slide.hidden(now));
    }
}

/// The slide from the `last` frame to `seen`: one starting as the strip
/// comes or goes, else `running` while the strip stays where it slides.
fn next(
    last: &Seen,
    seen: &Seen,
    running: Option<Slide>,
    painter: &Painter,
    now: Instant,
) -> Option<Slide> {
    match (&last.strip, &seen.strip) {
        (None, Some(place)) if !last.waiting => start(running, place, 0.0, painter, now),
        (Some(was), None) if !seen.waiting => start(running, was, 1.0, painter, now),
        (_, Some(place)) => running.filter(|slide| slide.place == *place),
        (_, None) => running.filter(|_| !seen.waiting),
    }
}

/// The slide of the strip at `place` to `to` (0 in place, 1 slid away)
/// at `now`: from where `running` has it, else from the other end, the
/// band the last frame drew taken from the scene `painter` painted for
/// it. `None` when a slide of a strip elsewhere moved that scene.
fn start(
    running: Option<Slide>,
    place: &StripPlace,
    to: f32,
    painter: &Painter,
    now: Instant,
) -> Option<Slide> {
    let (from, strip, under) = match running {
        Some(slide) if slide.place == *place => (slide.hidden(now), slide.strip, slide.under),
        Some(_) => return None,
        None => {
            let band = Some(painter.strip_band(place));
            // Opening, the last frame drew the chat; closing, the strip.
            if to < 0.5 {
                (1.0, None, band)
            } else {
                (0.0, band, None)
            }
        }
    };
    Some(Slide {
        motion: Transition::new(0.0, 1.0, now, FOLD_MOTION),
        from,
        to,
        place: place.clone(),
        strip,
        under,
    })
}
