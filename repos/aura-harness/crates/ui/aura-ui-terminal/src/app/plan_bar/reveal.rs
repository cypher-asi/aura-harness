//! When the chat bar's right end shows: its info and its PLAN button.
//!
//! Whether the bar over an agent has a PLAN button is only known once the
//! session sends the agent's plan (`SetPlan`), a while after the screen
//! switched to it: the session reads the agent's record and its plans
//! first. Drawn at once, the end would show the plan of the agent shown
//! before, then the button would come or go and the info beside it jump.
//! So a switch holds the end back ([`BarEnd::Hidden`]) until the plan
//! comes, then fades it in, laid out where it stays, over the chat's own
//! fade ([`FADE_IN`]). A plan that comes or goes later fades the end in
//! again at its new place rather than moving it. A session that sends no
//! plan within [`PLAN_WAIT_LIMIT`] gets the end shown all the same.
//!
//! While a front end's tests hold the waits (`App::hold_loading_waits`)
//! the end shows at once when the plan comes, with no fade, and the wait
//! never gives up, so frames drawn on a made-up clock stay alike.
//!
//! Its times are the frame clock's: the wait starts and the end is
//! revealed at the input's time (`App::input_now`), gives up as of the
//! next frame's (`App::next_frame_time`) and is drawn as of the frame's
//! own (`App::frame_now`). A test that holds that clock sees no time pass
//! but what it moves the clock by.

use super::super::run_log::FADE_IN;
use super::super::App;
use crate::app::BarEnd;
use std::time::{Duration, Instant};

/// How long the end waits for the agent's plan before it shows anyway.
pub(crate) const PLAN_WAIT_LIMIT: Duration = Duration::from_secs(1);

/// Where the bar's end is in being held back and faded in.
#[derive(Debug, Default)]
pub(crate) struct PlanReveal {
    /// When the agent on screen came on, while its plan is not known
    waiting_since: Option<Instant>,
    /// When the end was last revealed, to fade it in; `None` once it
    /// shows without a fade
    revealed_at: Option<Instant>,
    /// Whether the agent had a plan when its end was last revealed
    shown: bool,
}

impl PlanReveal {
    /// Hold the end back until the plan of the agent just on screen comes.
    fn wait(&mut self, now: Instant) {
        self.waiting_since = Some(now);
        self.revealed_at = None;
        self.shown = false;
    }

    /// Show the end, the agent having a plan or not: fading in from
    /// `now`, or at once while the waits are `held`.
    fn reveal(&mut self, now: Instant, has_plan: bool, held: bool) {
        self.waiting_since = None;
        self.revealed_at = (!held).then_some(now);
        self.shown = has_plan;
    }

    /// The agent's plan came: reveal the end while it waits for it, or
    /// fade it in again when the plan came or went since it showed.
    /// Returns whether it was revealed.
    fn note(&mut self, now: Instant, has_plan: bool, held: bool) -> bool {
        let changed = self.waiting_since.is_some() || has_plan != self.shown;
        if changed {
            self.reveal(now, has_plan, held);
        }
        changed
    }

    /// Whether the wait for the plan gave up by `now`.
    fn wait_over(&self, now: Instant, held: bool) -> bool {
        !held
            && self
                .waiting_since
                .is_some_and(|since| now.saturating_duration_since(since) >= PLAN_WAIT_LIMIT)
    }

    /// How the end shows at `now`.
    fn end_at(&self, now: Instant) -> BarEnd {
        if self.waiting_since.is_some() {
            return BarEnd::Hidden;
        }
        let Some(at) = self.revealed_at else {
            return BarEnd::Shown;
        };
        let elapsed = now.saturating_duration_since(at);
        if elapsed >= FADE_IN {
            return BarEnd::Shown;
        }
        BarEnd::Fading(elapsed.as_secs_f32() / FADE_IN.as_secs_f32())
    }
}

impl App {
    /// Hold the chat bar's end back until the plan of the agent just put
    /// on screen comes.
    pub(in crate::app) fn wait_for_plan(&mut self) {
        let now = self.input_now();
        self.plan_bar.reveal.wait(now);
    }

    /// The plan of the agent on screen came, or changed: show the bar's
    /// end if it waited for it, or fade it in again if the PLAN button
    /// comes or goes.
    pub(in crate::app) fn note_plan(&mut self) {
        let has_plan = self.header_plan().is_some();
        let held = self.switching.waits_held;
        let now = self.input_now();
        if self.plan_bar.reveal.note(now, has_plan, held) {
            self.ticks.redraw = true;
        }
    }

    /// Show the bar's end now, with the plan known so far: the session
    /// sends nothing more for the agent on screen.
    pub(in crate::app) fn reveal_plan_end(&mut self) {
        let has_plan = self.header_plan().is_some();
        let held = self.switching.waits_held;
        let now = self.input_now();
        self.plan_bar.reveal.reveal(now, has_plan, held);
        self.ticks.redraw = true;
    }

    /// Show the bar's end if the plan did not come within
    /// [`PLAN_WAIT_LIMIT`]. Returns whether it was shown, which the
    /// screen draws.
    pub(in crate::app) fn take_plan_wait_due(&mut self) -> bool {
        let now = self.next_frame_time();
        let due = (self.plan_bar.reveal).wait_over(now, self.switching.waits_held);
        if due {
            self.reveal_plan_end();
        }
        due
    }

    /// How the right end of the chat bar over an agent shows: its info
    /// and its PLAN button. A bar over no agent shows it as it is.
    #[must_use]
    pub(crate) fn bar_end(&self) -> BarEnd {
        if self.no_agent_on_screen() {
            return BarEnd::Shown;
        }
        self.plan_bar.reveal.end_at(self.frame_now())
    }

    /// Whether the chat bar's end is fading in, which takes a frame each
    /// tick.
    pub(in crate::app) fn bar_end_fading(&self) -> bool {
        matches!(self.bar_end(), BarEnd::Fading(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{PlanView, UiCommand};

    fn faded(end: BarEnd) -> f32 {
        match end {
            BarEnd::Fading(part) => part,
            other => panic!("not fading: {other:?}"),
        }
    }

    #[test]
    fn the_end_waits_for_the_plan_then_fades_in_over_fade_in() {
        let start = Instant::now();
        let mut reveal = PlanReveal::default();
        assert_eq!(reveal.end_at(start), BarEnd::Shown, "no agent switched to");
        reveal.wait(start);
        assert_eq!(reveal.end_at(start + FADE_IN * 4), BarEnd::Hidden);

        let came = start + FADE_IN;
        assert!(reveal.note(came, true, false), "the plan came");
        assert!(faded(reveal.end_at(came)).abs() < f32::EPSILON);
        let half = faded(reveal.end_at(came + FADE_IN / 2));
        assert!((half - 0.5).abs() < 0.01, "{half}");
        assert_eq!(reveal.end_at(came + FADE_IN), BarEnd::Shown);
    }

    #[test]
    fn a_plan_coming_or_going_fades_the_end_again_and_the_same_plan_does_not() {
        let start = Instant::now();
        let mut reveal = PlanReveal::default();
        reveal.wait(start);
        assert!(reveal.note(start, false, false), "no plan, still known");
        let later = start + FADE_IN * 2;
        assert_eq!(reveal.end_at(later), BarEnd::Shown);
        assert!(!reveal.note(later, false, false), "still none");

        assert!(reveal.note(later, true, false), "a plan was made");
        assert!(matches!(reveal.end_at(later), BarEnd::Fading(_)));
        let after = later + FADE_IN;
        assert!(!reveal.note(after, true, false), "its todos moved on");
        assert_eq!(reveal.end_at(after), BarEnd::Shown);
        assert!(reveal.note(after, false, false), "the plan went");
        assert!(matches!(reveal.end_at(after), BarEnd::Fading(_)));
    }

    #[test]
    fn with_no_plan_the_end_shows_after_the_wait_limit() {
        let start = Instant::now();
        let mut reveal = PlanReveal::default();
        reveal.wait(start);
        assert!(!reveal.wait_over(start + PLAN_WAIT_LIMIT / 2, false));
        assert!(reveal.wait_over(start + PLAN_WAIT_LIMIT, false));
        assert!(
            !reveal.wait_over(start + PLAN_WAIT_LIMIT * 9, true),
            "held waits never give up"
        );
    }

    #[test]
    fn held_waits_show_the_end_at_once_without_a_fade() {
        let start = Instant::now();
        let mut reveal = PlanReveal::default();
        reveal.wait(start);
        assert!(reveal.note(start, true, true));
        assert_eq!(reveal.end_at(start), BarEnd::Shown);
    }

    fn plan() -> UiCommand {
        UiCommand::SetPlan(Some(PlanView {
            path: ".aura/plans/a.plan.md".to_string(),
            ..PlanView::default()
        }))
    }

    #[test]
    fn a_switch_hides_the_end_until_the_agents_plan_comes() {
        let mut app = App::new();
        app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
        assert_eq!(app.bar_end(), BarEnd::Hidden, "the first agent");
        app.process_command(UiCommand::SetPlan(None));
        assert_ne!(app.bar_end(), BarEnd::Hidden);

        app.process_command(UiCommand::SetActiveAgent("bb".to_string()));
        assert_eq!(app.bar_end(), BarEnd::Hidden, "another agent");
        assert!(!app.bar_end_fading());
        let _ = app.take_redraw();
        app.process_command(plan());
        assert_ne!(app.bar_end(), BarEnd::Hidden);
        assert!(app.take_redraw(), "the reveal is drawn");
    }

    #[test]
    fn a_plan_for_another_agent_keeps_the_end_hidden() {
        let mut app = App::new();
        app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
        app.process_command(UiCommand::ForAgent {
            agent_id: "bb".to_string(),
            command: Box::new(plan()),
        });
        assert_eq!(app.bar_end(), BarEnd::Hidden);
    }

    #[test]
    fn a_failed_switch_shows_the_end_of_the_agent_kept() {
        let (tx, _rx) = tokio::sync::mpsc::channel(8);
        let mut app = App::new().with_event_sender(tx);
        let agent = |id: &str| crate::events::AgentSummary {
            id: id.to_string(),
            name: id.to_uppercase(),
            ..Default::default()
        };
        app.process_command(UiCommand::SetAgents(vec![agent("aa"), agent("bb")]));
        app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
        app.process_command(UiCommand::SetPlan(None));
        assert!(app.switch_on_screen("bb"));
        assert_eq!(app.bar_end(), BarEnd::Hidden);

        app.process_command(UiCommand::SwitchFailed("bb".to_string()));
        assert_eq!(app.active_agent_id(), "aa");
        assert_ne!(app.bar_end(), BarEnd::Hidden);
    }
}
