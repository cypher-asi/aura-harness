//! A click anywhere on a BENCH item, its first line included, is on the
//! item, not on the search row over the list, at every display scale:
//! the pointer is mapped through the rows where they are painted.

use super::*;
use crate::geom::Size;
use aura_ui::events::{AgentSummary, BenchStatus, BenchView};
use aura_ui_terminal::{AgentsTab, ListBand};

/// An agent that is not at work, in `project`, `depth` levels down.
fn idle(id: &str, project: &str, depth: usize) -> AgentSummary {
    AgentSummary {
        id: id.into(),
        name: format!("Agent {id}"),
        zns_id: format!("0://terminal/{id}"),
        depth,
        project: Some(project.into()),
        ..AgentSummary::default()
    }
}

fn bench(id: &str, title: &str) -> BenchView {
    BenchView {
        id: id.into(),
        name: format!("Compare {id}"),
        title: title.into(),
        status: BenchStatus::Done,
        ..BenchView::default()
    }
}

/// The benchmarks listed, newest first, by title and id: `b1` has
/// agents to unfold over.
const BENCHES: [(&str, &str); 2] = [("speed the lexer", "b9"), ("fix the parser", "b1")];

/// BENCH with [`BENCHES`] listed, in a window `size` plain pixels big on
/// a display of `scale`, drawn.
fn bench_stage(size: (f32, f32), scale: f32) -> Stage {
    let mut stage = stage();
    stage
        .shell
        .resized(Size::new(size.0 * scale, size.1 * scale), scale);
    stage.shell.commands([
        UiCommand::SetAgents(vec![
            idle("b1", "bench", 0),
            idle("b2", "bench", 1),
            idle("b3", "bench", 1),
        ]),
        UiCommand::BenchList {
            benches: vec![bench("b1", BENCHES[1].0), bench("b9", BENCHES[0].0)],
        },
    ]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Bench));
    stage.draw();
    stage
}

/// The band BENCH's list is drawn in.
fn bench_band(stage: &Stage) -> ListBand {
    let tui = &stage.shell.tabs.front().tui;
    let band = tui.list_bands().first().cloned();
    band.expect("BENCH is a band at the desktop's pitch")
}

/// Where grid row `row` of the list is painted: the window's pixel rows
/// from its top to the next row's.
fn painted_span(stage: &Stage, row: u16) -> (f32, f32) {
    let shell = &stage.shell;
    let band = bench_band(stage);
    let grid = (shell.cells.as_slice(), usize::from(shell.cols));
    let k = row - band.rows.start;
    let (top, next) = crate::paint::band_row_span(&band, shell.metrics, grid, k);
    let origin = shell.metrics.origin(shell.grid_area(), shell.cols);
    let bar = tab_bar::height(&shell.metrics);
    let band_top = origin.y + bar + f32::from(band.rows.start) * shell.metrics.cell.height;
    (band_top + top, band_top + next)
}

/// The window's x at the middle of grid column `col`.
fn column_x(stage: &Stage, col: u16) -> f32 {
    let shell = &stage.shell;
    let origin = shell.metrics.origin(shell.grid_area(), shell.cols);
    origin.x + (f32::from(col) + 0.5) * shell.metrics.cell.width
}

/// The grid row of the list that holds `text`, and the column it starts
/// in, in the list's own columns (the chat panel may show it too).
fn cell_of(stage: &Stage, text: &str) -> (u16, u16) {
    let band = bench_band(stage);
    let columns = usize::from(band.columns.start)..usize::from(band.columns.end);
    let screen = stage.shell.text();
    let found = band.rows.clone().find_map(|row| {
        let line: Vec<char> = screen.lines().nth(usize::from(row))?.chars().collect();
        let line: String = line.get(columns.clone())?.iter().collect();
        let at = line.find(text).map(|byte| line[..byte].chars().count())?;
        Some((row, band.columns.start + u16::try_from(at).ok()?))
    });
    found.unwrap_or_else(|| panic!("{text} in the list"))
}

fn click(stage: &mut Stage, at: Point) {
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
}

/// The pixel rows to press on inside `span`: its first and last whole
/// pixel and a few between.
fn pixels_of((top, next): (f32, f32)) -> Vec<f32> {
    let (first, last) = (top.ceil() + 0.5, next.floor() - 0.5);
    let mut ys: Vec<f32> = (0..=4u8)
        .map(|n| first + (last - first) * f32::from(n) / 4.0)
        .collect();
    ys.dedup();
    ys
}

/// The top pixel rows of the glyphs painted on columns `cols` between
/// window rows `ys`.
#[allow(clippy::cast_precision_loss)]
fn glyph_tops(stage: &Stage, cols: (u16, u16), (top, bottom): (f32, f32)) -> Vec<f32> {
    let (left, right) = (column_x(stage, cols.0), column_x(stage, cols.1));
    stage
        .shell
        .painter
        .scene()
        .quads
        .iter()
        .filter(|quad| quad.fill == crate::scene::Fill::Mask)
        .map(|quad| (quad.x as f32, quad.y as f32))
        .filter(|(x, y)| (left..right).contains(x) && (top..bottom).contains(y))
        .map(|(_, y)| y)
        .collect()
}

/// The list's lines as the window shows them, in its own columns.
fn list_lines(stage: &Stage) -> Vec<String> {
    let band = bench_band(stage);
    let columns = usize::from(band.columns.start)..usize::from(band.columns.end);
    band.rows
        .map(|y| {
            let row = stage.shell.shown_row(y);
            let cells = row.get(columns.clone()).unwrap_or_default();
            cells.iter().map(ratatui::buffer::Cell::symbol).collect()
        })
        .collect()
}

/// The sizes and display scales the list is checked at.
const DISPLAYS: [((f32, f32), f32); 4] = [
    ((1280.0, 800.0), 1.0),
    ((1440.0, 900.0), 1.25),
    ((1280.0, 800.0), 1.5),
    ((1512.0, 982.0), 2.0),
];

/// Fails unless `title`'s glyphs are painted inside `span`, where the
/// pointer finds its row, and none in the half row over it.
fn assert_painted_in(stage: &Stage, title: &str, (col, span): (u16, (f32, f32))) {
    let glyphs = glyph_tops(stage, (col, col + 3), span);
    let height = span.1 - span.0;
    let above = glyph_tops(stage, (col, col + 3), (span.0 - height / 2.0, span.0));
    assert!(
        !glyphs.is_empty() && above.is_empty(),
        "{title}: painted at {above:?} {glyphs:?}, pointed at {span:?}"
    );
}

#[test]
fn every_pixel_of_a_benchmarks_first_line_shows_it() {
    for (size, scale) in DISPLAYS {
        let mut stage = bench_stage(size, scale);
        for (n, (title, id)) in BENCHES.into_iter().enumerate() {
            let (row, col) = cell_of(&stage, title);
            let span = painted_span(&stage, row);
            assert_painted_in(&stage, &format!("{title} at {scale}x"), (col, span));
            let (other, _) = cell_of(&stage, BENCHES[1 - n].0);
            for y in pixels_of(span) {
                // Show the other one first, so each press has to show it.
                let away = super::support::cell_point(&stage, col + 2, other);
                click(&mut stage, away);
                let at = Point::new(column_x(&stage, col + 2), y);
                click(&mut stage, at);
                let mode = format!("{:?}", stage.shell.tabs.front().tui.bench().mode);
                assert_eq!(
                    mode,
                    format!("Some(Detail({id:?}))"),
                    "{title} at {scale}x, pixel row {y} of {span:?}"
                );
            }
        }
    }
}

#[test]
fn the_search_row_still_takes_its_own_clicks() {
    for (size, scale) in DISPLAYS {
        let mut stage = bench_stage(size, scale);
        let (row, col) = cell_of(&stage, "Search benchmarks");
        let span = painted_span(&stage, row);
        // Its lowest pixel row, right over the first benchmark.
        let last = span.1.floor() - 0.5;
        let at = Point::new(column_x(&stage, col + 2), last);
        click(&mut stage, at);
        stage.type_text("lexer");
        stage.draw();
        let list = list_lines(&stage);
        let shows = |text: &str| list.iter().any(|line| line.contains(text));
        assert!(shows("lexer"), "{scale}x: typed into the search");
        assert!(shows("speed the lexer"), "{scale}x: the match stays");
        assert!(
            !shows("fix the parser"),
            "{scale}x: the rest is filtered out"
        );
    }
}
