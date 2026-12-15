//! The input box sliding out of the Chat column and back when the chat
//! panel switches between CHAT and a tab that keeps the box away, TERMINAL
//! or SWARM ([`ChatTab::minimizes_input`], [`crate::paint::InputPlace`]).
//!
//! The terminal UI draws the new layout in the frame the switch happens
//! in. Here a switch is told from the frame before: the same window tab,
//! the same agent or channel, the same column in the same place, and the
//! chat tab flipping between CHAT and TERMINAL or SWARM as the box comes
//! or goes. That is the tab clicked, `$` typed, Esc out of the terminal or
//! SWARM, or a key that brings the box back on SWARM. A programmed
//! agent's panel (the merge runner's, the supervisor's) opening over the
//! chat slides the box away too, and closing slides it back, by Esc, its
//! close button or another agent coming on screen.
//! Anything else that brings the box or takes it away (another agent, a
//! resize, a view opened over the chat) shows the new layout at once.
//!
//! Invariants:
//! - A slide runs on the design system's fold motion ([`FOLD_MOTION`]),
//!   [`FOLD`] long and eased out, the same both ways, on the frame clock.
//! - A switch while the box moves starts a new motion from where the box
//!   is drawn to the new end, so nothing jumps.
//! - A slide past its [`FOLD`] is dropped before the frame is painted, so
//!   that frame is the plain one and nothing is left part way.
//! - Going to TERMINAL, the band comes from the last frame that drew the
//!   box: the scene as painted, when no slide had moved it, or the band a
//!   slide kept from each frame it drew with the box.
//!
//! [`FOLD`]: aura_ui::design::FOLD

use crate::paint::{InputBand, InputPlace, Painter, View};
use crate::tab::Tab;
use aura_ui::design::FOLD_MOTION;
use aura_ui_terminal::ChatTab;
use std::time::Instant;
use zui::motion::Transition;

/// What a frame shows in the Chat column, to tell a switch from the
/// frame before.
struct Showing<'a> {
    /// The window tab in front
    tab: u64,
    /// The agent or channel on screen
    agent: &'a str,
    chat_tab: ChatTab,
    /// Whether a programmed agent's panel (the merge runner's, the
    /// supervisor's) is over the chat, the box away under it
    programmed: bool,
    /// Where the Chat column is painted; `None` without one
    place: Option<InputPlace>,
}

/// What the last frame showed.
#[derive(Debug)]
struct Seen {
    tab: u64,
    agent: String,
    chat_tab: ChatTab,
    programmed: bool,
    place: InputPlace,
}

/// The box on its way out or back.
#[derive(Debug)]
struct Slide {
    motion: Transition<f32>,
    /// How far it was hidden when the motion started, 0 to 1
    from: f32,
    /// Where it goes: 0 in place, 1 slid away
    to: f32,
    /// The band of the last frame that drew the box
    band: Option<InputBand>,
}

impl Slide {
    /// How far the box is hidden at `now`, 0 to 1.
    fn hidden(&self, now: Instant) -> f32 {
        self.from + (self.to - self.from) * self.motion.progress(now)
    }
}

/// The Chat column of the frames painted, and the box's slide.
#[derive(Debug, Default)]
pub(super) struct InputSlides {
    last: Option<Seen>,
    slide: Option<Slide>,
}

impl InputSlides {
    /// Whether the box is on the move at `now`, so frames are drawn.
    pub(super) fn sliding(&self, now: Instant) -> bool {
        self.slide
            .as_ref()
            .is_some_and(|slide| slide.motion.running(now))
    }

    /// How far the box is hidden at `now`, while it slides.
    #[cfg(test)]
    pub(super) fn hidden(&self, now: Instant) -> Option<f32> {
        self.slide.as_ref().map(|slide| slide.hidden(now))
    }

    /// Paint `view`, the frame of the window tab `front`, into `painter`
    /// at `now`, its input box where the slide has it.
    pub(super) fn paint(
        &mut self,
        painter: &mut Painter,
        view: &View<'_>,
        front: &Tab,
        now: Instant,
    ) {
        let tui = &front.tui;
        let showing = Showing {
            tab: front.id,
            agent: tui.active_agent_id(),
            chat_tab: tui.chat_tab(),
            programmed: tui.programmed_panel_open(),
            place: tui.input_slot().and_then(|slot| InputPlace::of(view, slot)),
        };
        self.before_paint(showing, painter, now);
        painter.paint(view);
        self.after_paint(painter, now);
    }

    /// Before the frame `showing` is painted over the last one, which
    /// `painter` still holds: start, turn back, carry on or end the slide.
    fn before_paint(&mut self, showing: Showing<'_>, painter: &Painter, now: Instant) {
        let last = self.last.take();
        let slide = self.slide.take();
        let Some(place) = showing.place else {
            return;
        };
        let same = last
            .as_ref()
            .filter(|last| last.tab == showing.tab && last.place.same_column(&place));
        self.slide = match same {
            Some(last) if last.place.shows_box() == place.shows_box() => slide
                .filter(|slide| slide.motion.running(now))
                .filter(|_| last.agent == showing.agent),
            Some(last)
                if is_switch(last, (showing.agent, showing.chat_tab, showing.programmed)) =>
            {
                Some(start(slide, last, &place, painter, now))
            }
            _ => None,
        };
        let mut agent = last.map(|last| last.agent).unwrap_or_default();
        showing.agent.clone_into(&mut agent);
        self.last = Some(Seen {
            tab: showing.tab,
            agent,
            chat_tab: showing.chat_tab,
            programmed: showing.programmed,
            place,
        });
    }

    /// After the frame is painted into `painter`: keep its band when it
    /// drew the box, and slide the box `now`'s share of the way.
    fn after_paint(&mut self, painter: &mut Painter, now: Instant) {
        let (Some(slide), Some(last)) = (self.slide.as_mut(), self.last.as_ref()) else {
            return;
        };
        if let Some(band) = painter.input_band(&last.place) {
            slide.band = Some(band);
        }
        painter.slide_input(&last.place, slide.band.as_ref(), slide.hidden(now));
    }
}

/// Whether a frame showing `agent` on `chat_tab`, a programmed agent's
/// panel over it or not, after the `last` one is a switch that slides the
/// box: a programmed agent's panel opening or closing (by Esc, its close
/// button or another agent coming on screen), or, for the same agent, the
/// chat tab switching ([`is_tab_switch`]).
fn is_switch(last: &Seen, (agent, chat_tab, programmed): (&str, ChatTab, bool)) -> bool {
    last.programmed != programmed || (last.agent == agent && is_tab_switch(last.chat_tab, chat_tab))
}

/// Whether the chat tab going `from` one `to` another is a switch
/// between the conversation and a tab that keeps the box away
/// ([`ChatTab::minimizes_input`]): TERMINAL or SWARM.
const fn is_tab_switch(from: ChatTab, to: ChatTab) -> bool {
    match (from, to) {
        (ChatTab::Chat, other) | (other, ChatTab::Chat) => other.minimizes_input(),
        _ => false,
    }
}

/// The slide a switch to `place` starts at `now`, from the `last` frame:
/// from where `running` has the box, when a slide was under way, else
/// from where the last frame drew it, its band taken from the scene
/// `painter` painted for it.
fn start(
    running: Option<Slide>,
    last: &Seen,
    place: &InputPlace,
    painter: &Painter,
    now: Instant,
) -> Slide {
    let to = if place.shows_box() { 0.0 } else { 1.0 };
    let (from, band) = match running {
        Some(slide) => {
            let from = slide.hidden(now);
            (from, slide.band.or_else(|| painter.input_band(&last.place)))
        }
        None => (1.0 - to, painter.input_band(&last.place)),
    };
    Slide {
        motion: Transition::new(0.0, 1.0, now, FOLD_MOTION),
        from,
        to,
        band,
    }
}
