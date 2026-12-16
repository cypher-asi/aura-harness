//! The one motion model: transitions turned round mid-flight, presence,
//! expand and flash.

use std::time::{Duration, Instant};
use zui::motion::{Easing, Expand, Flash, MotionSpec, Phase, Presence, Transition};

const MS: fn(u64) -> Duration = Duration::from_millis;

fn spec() -> MotionSpec {
    MotionSpec::STANDARD
}

#[test]
fn a_transition_runs_its_curve_and_settles() {
    let t0 = Instant::now();
    let t = Transition::new(0.0_f32, 10.0, t0, spec());
    assert!(t.value(t0).abs() < 1e-6);
    assert!(
        (t.value(t0 + MS(75)) - 8.75).abs() < 1e-3,
        "cubic out at half time"
    );
    assert!((t.value(t0 + MS(150)) - 10.0).abs() < 1e-6);
    assert!(t.running(t0 + MS(149)));
    assert!(!t.running(t0 + MS(150)));
}

#[test]
fn turned_round_it_carries_on_from_where_it_got_to_both_ways() {
    let t0 = Instant::now();
    for turn_at in [10, 40, 75, 120, 149] {
        let mut t = Transition::new(0.0_f32, 1.0, t0, spec());
        let at = t0 + MS(turn_at);
        let before = t.value(at);
        t.retarget(0.0, at);
        assert!(
            (t.value(at) - before).abs() < 1e-3,
            "no jump turning back at {turn_at} ms"
        );
        assert!(t.value(at + MS(1)) < before, "it heads back");
        // Back no later than a whole motion after turning.
        assert!(!t.running(at + MS(150)));
        // And round again: still no jump.
        let again = at + MS(20);
        let mid = t.value(again);
        t.retarget(1.0, again);
        assert!((t.value(again) - mid).abs() < 1e-3, "no jump turning again");
    }
}

#[test]
fn turning_round_is_the_fold_motions_reversal() {
    // aura_ui::design::FoldMotion::reversed: elapsed = FOLD * (1 - cbrt(done)).
    let t0 = Instant::now();
    let mut t = Transition::new(0.0_f32, 1.0, t0, spec());
    let at = t0 + MS(50);
    let done = t.progress(at);
    t.retarget(0.0, at);
    let back_elapsed = 0.150 * (1.0 - done.cbrt());
    let ends = at + Duration::from_secs_f32(0.150 - back_elapsed);
    assert!(t.running(ends - MS(2)));
    assert!(!t.running(ends + MS(2)));
}

#[test]
fn sent_elsewhere_it_starts_from_its_value() {
    let t0 = Instant::now();
    let mut t = Transition::new(0.0_f32, 10.0, t0, MotionSpec::new(MS(100), Easing::Linear));
    t.retarget(20.0, t0 + MS(50));
    assert!((t.value(t0 + MS(50)) - 5.0).abs() < 1e-3);
    assert!((t.value(t0 + MS(100)) - 12.5).abs() < 1e-3);
    assert_eq!(t.target(), 20.0);
}

#[test]
fn a_settled_value_moves_once_retargeted() {
    let t0 = Instant::now();
    let mut t = Transition::settled(3.0_f32, spec());
    assert!(!t.running(t0));
    assert!((t.value(t0) - 3.0).abs() < 1e-6);
    t.retarget(3.0, t0);
    assert!(!t.running(t0), "already there");
    t.retarget(5.0, t0);
    assert!(t.running(t0 + MS(1)));
}

#[test]
fn presence_enters_exits_and_reverses_mid_flight() {
    let t0 = Instant::now();
    let mut p = Presence::hidden(spec());
    assert_eq!(p.phase(t0), Phase::Hidden);
    assert!(!p.is_visible(t0));
    p.show(t0);
    assert_eq!(p.phase(t0 + MS(10)), Phase::Entering);
    let at = t0 + MS(60);
    let seen = p.visibility(at);
    p.hide(at);
    assert_eq!(p.phase(at), Phase::Exiting);
    assert!((p.visibility(at) - seen).abs() < 1e-3);
    assert_eq!(p.phase(at + MS(150)), Phase::Hidden);
    p.show(at + MS(200));
    assert_eq!(p.phase(at + MS(400)), Phase::Shown);
    assert!((p.visibility(at + MS(400)) - 1.0).abs() < 1e-6);
}

#[test]
fn expand_folds_and_turns_round() {
    let t0 = Instant::now();
    let mut e = Expand::new(false, spec());
    assert!(!e.is_open());
    e.toggle(t0);
    assert!(e.is_open());
    let at = t0 + MS(30);
    let shown = e.extent(100.0, at);
    e.toggle(at);
    assert!(!e.is_open());
    assert!((e.extent(100.0, at) - shown).abs() < 0.1);
    assert!(e.running(at + MS(10)));
    assert!(e.fraction(at + MS(200)).abs() < 1e-6);
}

#[test]
fn a_flash_holds_then_fades() {
    let t0 = Instant::now();
    let mut jump = Flash::new(MS(150), spec());
    assert!(!jump.is_on(t0));
    jump.fire(t0);
    assert!((jump.strength(t0 + MS(149)) - 1.0).abs() < 1e-6);
    let fading = jump.strength(t0 + MS(225));
    assert!(fading > 0.0 && fading < 1.0);
    assert!(!jump.is_on(t0 + MS(300)));
    let mut copied = Flash::new(Duration::from_secs(2), MotionSpec::INSTANT);
    copied.fire(t0);
    assert!(copied.is_on(t0 + MS(1999)));
    assert!(!copied.is_on(t0 + MS(2000)));
}
