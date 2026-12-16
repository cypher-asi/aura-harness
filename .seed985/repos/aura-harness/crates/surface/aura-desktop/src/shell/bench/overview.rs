//! The overview's frames with four desktops of conversation:
//! `cargo test --release -p aura-desktop -- --ignored --nocapture timings_overview`.

use super::super::keys::Press;
use super::super::overview::ZOOM_MOTION;
use super::{report, seed, stage, steps, Stage};
use crate::raster;
use crate::scene::Quad;
use crate::shell::snapshot::agent;
use crate::tab_bar::Hit;
use crate::text;
use aura_ui::events::UiCommand;
use std::time::{Duration, Instant};
use winit::event::MouseButton;
use winit::keyboard::{ModifiersState, NamedKey};

/// A display's frame.
const FRAME: Duration = Duration::from_millis(16);

/// The seeded session in the first desktop and three more desktops,
/// each with a turn of tool calls and a reply in it.
fn four_desktops(stage: &mut Stage) {
    seed(stage);
    steps(stage);
    let mut agents = vec![
        agent("a1", "Agent01", 0, Some("aura-harness")),
        agent("a2", "Reviewer", 1, None),
    ];
    for (id, name) in [("a3", "Agent03"), ("a4", "Agent04"), ("a5", "Agent05")] {
        let held = ModifiersState::CONTROL | ModifiersState::SHIFT;
        stage.key(held, Press::typing("T"));
        stage.pick_folder();
        agents.push(agent(id, name, 0, None));
        stage.apply([
            UiCommand::SetActiveAgent(id.into()),
            UiCommand::SetAgents(agents.clone()),
            UiCommand::SetActiveAgent(id.into()),
        ]);
        steps(stage);
    }
    stage.key(ModifiersState::ALT, Press::typing("1"));
    stage.shell.frame(stage.now);
}

/// Frames a display's frame apart for `time`, each timed.
fn frames_for(stage: &mut Stage, time: Duration) -> Vec<Duration> {
    let mut frames = Vec::new();
    let mut left = time;
    while !left.is_zero() {
        let step = FRAME.min(left);
        left -= step;
        stage.now += step;
        stage.shell.advance(stage.now);
        let t = Instant::now();
        stage.shell.frame(stage.now);
        frames.push(t.elapsed());
    }
    frames
}

/// What the frames of a zoom cost beyond their own time.
#[derive(Default)]
struct Zooming {
    /// Each frame painted on the CPU, as where there is no GPU
    rasters: Vec<Duration>,
    /// Per frame, the quads that differ from the frame before's, which
    /// the GPU is sent again, and the frame's quads
    changed: Vec<(usize, usize)>,
}

/// The frames of opening or closing, timed, each also painted on the
/// CPU and compared with the frame before: as many as the zoom
/// ([`ZOOM_MOTION`]) takes, and one more.
fn zoom_frames(stage: &mut Stage, zooming: &mut Zooming) -> Vec<Duration> {
    let mut frames = Vec::new();
    let mut last: Vec<Quad> = stage.shell.frame(stage.now).quads.clone();
    let mut pixels = Vec::new();
    let count = ZOOM_MOTION.duration.as_millis() / FRAME.as_millis() + 1;
    for _ in 0..count {
        stage.now += FRAME;
        stage.shell.advance(stage.now);
        let t = Instant::now();
        let scene = stage.shell.frame(stage.now);
        frames.push(t.elapsed());
        let t = Instant::now();
        text::with(|text| raster::paint(scene, text.atlas(), &mut pixels));
        zooming.rasters.push(t.elapsed());
        let changed = scene
            .quads
            .iter()
            .zip(&last)
            .filter(|(is, was)| is != was)
            .count();
        let added = scene.quads.len().saturating_sub(last.len());
        zooming.changed.push((changed + added, scene.quads.len()));
        last.clone_from(&scene.quads);
    }
    frames
}

/// Opening, settling (the desktops behind rendered offscreen, one a
/// frame), a frame of the overview at rest, switching with the arrows
/// (the desktop brought forward rendered and shrunk, the large size
/// gliding) and closing, with four desktops.
#[test]
#[ignore = "benchmark"]
fn timings_overview() {
    let mut stage = stage();
    four_desktops(&mut stage);
    assert_eq!(stage.shell.tabs.len(), 4);

    let mut zooming = Zooming::default();
    stage.click(Hit::Overview, MouseButton::Left);
    let mut opening = zoom_frames(&mut stage, &mut zooming);
    let mut settling = frames_for(&mut stage, FRAME * 6);
    let mut resting: Vec<Duration> = (0..60)
        .map(|_| {
            let t = Instant::now();
            stage.shell.frame(stage.now);
            t.elapsed()
        })
        .collect();
    let mut switching = Vec::new();
    for key in [NamedKey::ArrowRight; 3]
        .into_iter()
        .chain([NamedKey::ArrowLeft; 3])
    {
        stage.key(ModifiersState::empty(), Press::of(key));
        switching.extend(frames_for(&mut stage, Duration::from_millis(160)));
    }
    stage.key(ModifiersState::empty(), Press::of(NamedKey::Escape));
    let mut closing = zoom_frames(&mut stage, &mut zooming);
    assert!(!stage.shell.overview.shown());

    let mut transition: Vec<Duration> = opening.iter().chain(&closing).copied().collect();
    report(
        "overview: opening frame (live desktop scaled)",
        &mut opening,
    );
    report("overview: settling frame (offscreen shots)", &mut settling);
    report("overview: frame at rest (thumbnails only)", &mut resting);
    report("overview: frame while switching", &mut switching);
    report("overview: closing frame", &mut closing);
    report("overview: any frame of the zoom", &mut transition);
    report(
        "overview: zoom frame painted on the CPU",
        &mut zooming.rasters,
    );
    zooming.changed.sort_unstable();
    let middle = zooming.changed[zooming.changed.len() / 2];
    println!(
        "overview: quads sent again per zoom frame: median {} of {}, most {:?} \
         (the frames it starts and stops on change the whole list)",
        middle.0,
        middle.1,
        zooming.changed.last()
    );
}
