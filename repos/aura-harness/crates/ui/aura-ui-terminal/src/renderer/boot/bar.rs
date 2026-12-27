//! The progress bar of a running boot console.
//!
//! # Invariant
//!
//! Until a plan arrives the band sweeps the whole bar without a percent.
//! Then the solid cells and percent come from [`BootConsole::planned_fraction`].
//! Steps finished count whole, a running
//! step by its progress (an upload's bytes). So a bar reading `0%` has no
//! solid cell, and every solid cell is work done. The band of light that
//! passes over a running step is drawn in the empty glyph, never as fill.

use super::{clip, BODY};
use crate::components::BootConsole;
use crate::events::BootStageState;
use crate::renderer::text::display_width;
use crate::Theme;
use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};

/// Widest the progress bar gets.
const MAX_BAR_CELLS: usize = 48;

/// Milliseconds the band of light over a running step takes per cell.
const SWEEP_MS: u128 = 80;

/// Cells' worth of time the band waits off a step before passing again.
const BAND_GAP: u128 = 6;

/// The glyph of a cell of work done.
pub(super) const SOLID: char = '█';

/// The glyph of a cell still to do, the band included.
pub(super) const EMPTY: char = '░';

/// A cell of the bar: its glyph and color, and the running step whose
/// span it is in, for the band.
type BarCell = (char, Color, Option<usize>);

/// `██████░░░░░░░░░░  36%`: work done solid, in the color of the step it
/// is in, and what is left empty, with a band of light passing over the
/// running step's part. The percent and the solid cells are one number.
pub(super) fn bar_line(console: &BootConsole, width: usize, theme: &Theme) -> Line<'static> {
    let percent = console.planned_fraction().map(percent_of);
    let label = percent.map_or_else(String::new, |n| format!("  {n:>3}%"));
    let cells = width
        .saturating_sub(BODY.len() + display_width(&label))
        .clamp(4, MAX_BAR_CELLS);
    let mut look = match percent {
        Some(n) => bar_cells(console, (cells, solid_cells(n, cells)), theme),
        None => vec![(EMPTY, theme.colors.faint, Some(0)); cells],
    };
    let tick = console.started.elapsed().as_millis() / SWEEP_MS;
    sweep_bands(&mut look, tick, theme);
    let mut spans = bar_spans(&look);
    spans.push(Span::styled(label, Style::default().fg(theme.colors.text)));
    clip(Line::from(spans), width)
}

/// The percent a running console reads for `fraction`: rounded down,
/// and below 100 until it ends.
pub(super) fn percent_of(fraction: f64) -> u8 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let percent = (fraction * 100.0).floor().clamp(0.0, 99.0) as u8;
    percent
}

/// How many of `cells` are solid at `percent`: none at 0%.
pub(super) fn solid_cells(percent: u8, cells: usize) -> usize {
    cells * usize::from(percent) / 100
}

/// The bar's `cells` cells, the first `solid` of them done, before the
/// band of light passes over them.
fn bar_cells(console: &BootConsole, (cells, solid): (usize, usize), theme: &Theme) -> Vec<BarCell> {
    let steps = console.steps.len();
    let running = console
        .steps
        .iter()
        .position(|step| step.state == BootStageState::Running);
    (0..cells)
        .map(|i| {
            // The step whose span of the bar the cell is in.
            let index = (steps > 0).then(|| (i * steps / cells).min(steps - 1));
            if i < solid {
                let color = match index.map(|index| &console.steps[index].state) {
                    Some(BootStageState::Skipped(_)) => theme.colors.muted,
                    Some(BootStageState::Failed(_)) => crate::renderer::failure_color(theme),
                    _ => theme.colors.success,
                };
                return (SOLID, color, None);
            }
            let band = index.filter(|index| Some(*index) == running);
            (EMPTY, theme.colors.faint, band)
        })
        .collect()
}

/// Light the cell the band has reached, `tick` cells in, on each running
/// step's empty run.
fn sweep_bands(look: &mut [BarCell], tick: u128, theme: &Theme) {
    let mut i = 0;
    while i < look.len() {
        let Some(step) = look[i].2 else {
            i += 1;
            continue;
        };
        let len = look[i..].iter().take_while(|c| c.2 == Some(step)).count();
        #[allow(clippy::cast_possible_truncation)]
        let band = (tick % (len as u128 + BAND_GAP)) as usize;
        if band < len {
            look[i + band].1 = theme.colors.text;
        }
        i += len;
    }
}

/// The cells as spans after the body's indent, one per run of a color.
fn bar_spans(look: &[BarCell]) -> Vec<Span<'static>> {
    let mut spans: Vec<Span<'static>> = vec![Span::raw(BODY)];
    let mut run = String::new();
    let mut color = None;
    for &(glyph, fg, _) in look {
        if color.is_some_and(|c| c != fg) {
            spans.push(Span::styled(
                std::mem::take(&mut run),
                Style::default().fg(color.unwrap_or(fg)),
            ));
        }
        color = Some(fg);
        run.push(glyph);
    }
    if let Some(color) = color {
        spans.push(Span::styled(run, Style::default().fg(color)));
    }
    spans
}
