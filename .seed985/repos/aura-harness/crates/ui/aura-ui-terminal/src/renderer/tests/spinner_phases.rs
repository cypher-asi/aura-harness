//! The spinners of busy items in the left panel each start at their own
//! point in the lap, set by the item's id, so a column of busy agents
//! doesn't turn in lockstep, and an agent keeps its point however the
//! list is drawn or ordered. The animation frame is pinned, as a fixed
//! clock.

use super::*;
use crate::animation::{braille_frame, held_spinner_mark, spinner_phase};
use crate::events::{AgentSummary, UiCommand};

const NAMES: [&str; 4] = ["Alpha", "Bravo", "Charlie", "Delta"];

/// Four ids whose spinners have four different phases.
fn ids() -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for n in 0.. {
        let id = format!("agent-{n}");
        if ids
            .iter()
            .all(|seen| spinner_phase(seen) != spinner_phase(&id))
        {
            ids.push(id);
        }
        if ids.len() == NAMES.len() {
            break;
        }
    }
    ids
}

/// The busy agents of `ids`, named [`NAMES`], in a project of their own.
fn busy(ids: &[String]) -> Vec<AgentSummary> {
    ids.iter()
        .zip(NAMES)
        .map(|(id, name)| AgentSummary {
            id: id.clone(),
            name: name.to_string(),
            project: Some("aura".to_string()),
            running: true,
            ..AgentSummary::default()
        })
        .collect()
}

/// The left panel's rows on frame `frame`.
fn panel_at(app: &mut crate::App, frame: usize) -> Vec<String> {
    app.set_animation_frame(frame);
    agents_panel(&render_rows(app, 200))
}

/// The braille glyph in the row naming `name`.
fn spinner_of(panel: &[String], name: &str) -> char {
    let row = row_naming(panel, name);
    row.chars()
        .find(|c| ('\u{2801}'..='\u{28ff}').contains(c))
        .unwrap_or_else(|| panic!("no spinner on {row:?}"))
}

#[test]
fn busy_agents_of_different_ids_show_different_glyphs_at_once() {
    let ids = ids();
    let mut app = crate::App::new();
    app.process_command(UiCommand::SetAgents(busy(&ids)));
    let frame = 23;
    let panel = panel_at(&mut app, frame);
    let glyphs: Vec<char> = NAMES.iter().map(|name| spinner_of(&panel, name)).collect();
    for (id, (name, glyph)) in ids.iter().zip(NAMES.iter().zip(&glyphs)) {
        assert_eq!(
            *glyph,
            braille_frame(frame + spinner_phase(id)),
            "{name} turns from its own phase"
        );
    }
    for (a, glyph) in glyphs.iter().enumerate() {
        assert!(
            !glyphs[a + 1..].contains(glyph),
            "{} shares its glyph: {glyphs:?}",
            NAMES[a]
        );
    }
}

#[test]
fn an_agent_shows_the_same_glyph_for_the_same_frame_after_a_redraw_and_a_reorder() {
    let ids = ids();
    let mut app = crate::App::new();
    app.process_command(UiCommand::SetAgents(busy(&ids)));
    let frame = 57;
    let before = panel_at(&mut app, frame);
    let again = panel_at(&mut app, frame);
    let mut reversed = busy(&ids);
    reversed.reverse();
    app.process_command(UiCommand::SetAgents(reversed));
    let reordered = panel_at(&mut app, frame);
    for name in NAMES {
        let glyph = spinner_of(&before, name);
        assert_eq!(spinner_of(&again, name), glyph, "{name}, redrawn");
        assert_eq!(spinner_of(&reordered, name), glyph, "{name}, reordered");
    }
    let next = panel_at(&mut app, frame + 1);
    for (id, name) in ids.iter().zip(NAMES) {
        assert_eq!(
            spinner_of(&next, name),
            braille_frame(frame + 1 + spinner_phase(id)),
            "{name} still turns a glyph a frame"
        );
    }
}

#[test]
fn on_the_desktop_each_agent_holds_its_phases_mark() {
    let ids = ids();
    let mut app = crate::App::new();
    app.process_command(UiCommand::SetAgents(busy(&ids)));
    app.set_instanced_motion(true);
    let panel = panel_at(&mut app, 0);
    for (id, name) in ids.iter().zip(NAMES) {
        let row = row_naming(&panel, name);
        assert!(
            row.contains(held_spinner_mark(spinner_phase(id))),
            "{name} holds phase {}: {row:?}",
            spinner_phase(id)
        );
    }
}
