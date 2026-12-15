//! The bar and the steps of a reconnect or a node update: the bar reads
//! what is done and nothing more, an upload shows its bytes and speed, a
//! quiet console names the step it waits on, and a failed step is red.

use super::bar::{EMPTY, SOLID};
use super::*;
use crate::events::{BootPlanStep, BootUpdate};
use std::time::{Duration, Instant};

fn text(lines: &[Line<'_>]) -> String {
    lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A node update's console: its plan, and `states` for its first steps.
fn update(states: &[(&str, BootStageState)]) -> BootConsole {
    let mut console = BootConsole::new("u1", "Updating its cloud node");
    let plan = [
        ("check_version", "Checking its aura version"),
        ("upload_build", "Uploading build"),
        ("check_build", "Checking the build starts"),
        ("install_build", "Installing build"),
    ];
    console.apply(BootUpdate::Plan(
        plan.iter()
            .map(|(key, label)| BootPlanStep {
                key: (*key).into(),
                label: (*label).into(),
            })
            .collect(),
    ));
    for (key, state) in states {
        let label = plan.iter().find(|(k, _)| k == key).map_or("", |(_, l)| *l);
        console.apply(BootUpdate::Stage {
            key: (*key).into(),
            label: label.into(),
            state: state.clone(),
        });
    }
    console
}

fn bar_of(console: &BootConsole) -> String {
    let lines = boot_lines(console, false, "⠋", (80, false), &Theme::cyber()).0;
    text(&lines[1..2])
}

#[test]
fn a_bar_at_nought_percent_has_no_fill() {
    let console = update(&[("check_version", BootStageState::Running)]);
    let bar = bar_of(&console);
    assert!(bar.ends_with("  0%"), "{bar}");
    let filled = bar.chars().filter(|c| matches!(c, '█' | '▓' | '▒')).count();
    assert_eq!(filled, 0, "nothing done, nothing drawn full: {bar}");
    assert!(bar.contains(EMPTY), "{bar}");
    let none = bar_of(&BootConsole::new("u0", "Reconnecting…"));
    assert!(none.ends_with("  0%") && !none.contains(SOLID), "{none}");
}

#[test]
fn the_bar_fills_with_finished_steps_and_the_uploads_bytes() {
    let mut console = update(&[
        ("check_version", BootStageState::Done { ms: 40 }),
        ("upload_build", BootStageState::Running),
    ]);
    console.apply(BootUpdate::Progress {
        key: "upload_build".into(),
        done: 4096,
        total: 8192,
    });
    let bar = bar_of(&console);
    // One of four steps done and half the upload: 37%.
    assert!(bar.ends_with(" 37%"), "{bar}");
    let solid = bar.chars().filter(|c| *c == SOLID).count();
    let cells = bar.chars().filter(|c| *c == SOLID || *c == EMPTY).count();
    assert_eq!(solid, cells * 37 / 100, "{bar}");
    let shown = text(&boot_lines(&console, false, "⠋", (100, false), &Theme::cyber()).0);
    assert!(
        shown.contains("Uploading build  50% · 4.0 KiB of 8.0 KiB"),
        "{shown}"
    );
}

#[test]
fn a_quiet_console_names_the_step_it_waits_on_and_a_slow_one() {
    let mut console = update(&[
        ("check_version", BootStageState::Done { ms: 40 }),
        ("upload_build", BootStageState::Done { ms: 900 }),
        ("check_build", BootStageState::Running),
    ]);
    console.last_update = Instant::now() - Duration::from_secs(20);
    let header = text(&boot_lines(&console, false, "⠋", (140, false), &Theme::cyber()).0[..1]);
    assert!(
        header.contains("no news for 20.0s from Checking the build starts"),
        "{header}"
    );
    assert!(!header.contains("longer than usual"), "{header}");
    if let Some(step) = console.steps.iter_mut().find(|s| s.key == "check_build") {
        step.started = Some(Instant::now() - Duration::from_secs(120));
    }
    let shown = text(&boot_lines(&console, false, "⠋", (140, false), &Theme::cyber()).0);
    assert!(
        shown.contains("from Checking the build starts, longer than usual"),
        "{shown}"
    );
    assert!(shown.contains("2m 00s, longer than usual"), "{shown}");
}

#[test]
fn a_failed_step_shows_its_reason_in_the_failure_red() {
    let theme = Theme::cyber();
    let console = update(&[
        ("check_version", BootStageState::Done { ms: 40 }),
        (
            "upload_build",
            BootStageState::Failed("no space left on the machine".into()),
        ),
    ]);
    let lines = boot_lines(&console, false, "⠋", (120, false), &theme).0;
    let reason = lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .find(|span| span.content.contains("no space left"))
        .expect("the reason");
    assert_eq!(
        reason.style.fg,
        Some(crate::renderer::failure_color(&theme))
    );
}
