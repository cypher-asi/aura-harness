use super::*;

impl Stage {
    /// Draw a frame, so what is pointed at is where it was drawn.
    pub(super) fn draw(&mut self) {
        self.hold_real_time();
        self.shell.frame(self.now);
    }

    /// Press and let go of `button` on a box of the tab bar.
    pub fn click(&mut self, hit: Hit, button: MouseButton) {
        self.draw();
        let at = self.shell.bar.spot(hit).expect("the box is drawn");
        self.shell.pointer_moved(at);
        self.shell.button(button, true, self.now);
        self.shell.button(button, false, self.now);
        self.draw();
    }

    /// Press the left button on a box of the tab bar and let go over
    /// another.
    pub fn drag_tab(&mut self, from: Hit, to: Hit) {
        self.draw();
        let from = self.shell.bar.spot(from).expect("the box is drawn");
        let to = self.shell.bar.spot(to).expect("the box is drawn");
        self.shell.pointer_moved(from);
        self.shell.button(MouseButton::Left, true, self.now);
        self.shell.pointer_moved(to);
        self.shell.button(MouseButton::Left, false, self.now);
        self.draw();
    }

    /// Press the left button at `from` on the grid's part of the
    /// window and let go at `to`.
    pub fn drag(&mut self, from: Point, to: Point) {
        self.draw();
        let bar = tab_bar::height(&self.shell.metrics);
        let on_window = |at: Point| Point::new(at.x, at.y + bar);
        self.shell.pointer_moved(on_window(from));
        self.shell.button(MouseButton::Left, true, self.now);
        self.shell.pointer_moved(on_window(to));
        self.shell.button(MouseButton::Left, false, self.now);
        self.draw();
    }

    pub(super) fn chat(&self) -> PaneChrome {
        let tui = &self.shell.tabs.front().tui;
        let pane = tui.pane_chrome().iter().find(|c| c.pane == Pane::Chat);
        pane.expect("the chat has a bar").clone()
    }
}

/// The window point at the middle of cell `(col, row)` of the grid, as
/// it is painted: a list row at a taller pitch is pointed at in its band.
pub(super) fn cell_point(stage: &Stage, col: u16, row: u16) -> Point {
    let (cell, area) = (stage.shell.metrics.cell, stage.shell.grid_area());
    let origin = stage.shell.metrics.origin(area, stage.shell.cols);
    let bar = tab_bar::height(&stage.shell.metrics);
    let x = origin.x + (f32::from(col) + 0.5) * cell.width;
    let bands = stage.shell.tabs.front().tui.list_bands();
    let band = bands
        .iter()
        .find(|band| band.rows.contains(&row) && band.columns.contains(&col));
    if let Some(band) = band {
        let grid = (stage.shell.cells.as_slice(), usize::from(stage.shell.cols));
        let k = row - band.rows.start;
        let (top, next) = crate::paint::band_row_span(band, stage.shell.metrics, grid, k);
        let band_top = origin.y + bar + f32::from(band.rows.start) * cell.height;
        return Point::new(x, band_top + (top + next) / 2.0);
    }
    Point::new(x, origin.y + (f32::from(row) + 0.5) * cell.height + bar)
}

/// The grid row whose shown text contains `needle`.
pub(super) fn row_of(stage: &Stage, needle: &str) -> u16 {
    let row = stage
        .shell
        .text()
        .lines()
        .position(|text| text.contains(needle));
    u16::try_from(row.expect(needle)).unwrap()
}

/// A left click on `glyph` in grid row `row`.
pub(super) fn click_glyph(stage: &mut Stage, row: u16, glyph: &str) {
    let on_row = stage.shell.shown_row(row);
    let col = on_row.iter().position(|cell| cell.symbol() == glyph);
    let col = u16::try_from(col.expect(glyph)).unwrap();
    stage.shell.pointer_moved(cell_point(stage, col, row));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
}

/// The cell where `needle` starts on screen, if it is drawn.
pub(super) fn cell_of(stage: &Stage, needle: &str) -> Option<Position> {
    (0..stage.shell.rows).find_map(|row| {
        let cells = stage.shell.shown_row(row);
        let mut text = String::new();
        let mut starts = Vec::new();
        for cell in cells.iter() {
            starts.push(text.len());
            text.push_str(cell.symbol());
        }
        let at = text.find(needle)?;
        let col = starts.partition_point(|&start| start < at);
        Some(Position::new(u16::try_from(col).unwrap(), row))
    })
}

/// The first `+N more` on screen, as it reads.
pub(super) fn more_label(stage: &Stage) -> Option<String> {
    let text = stage.shell.text();
    text.lines().find_map(|line| {
        let start = line.find('+')?;
        let rest = &line[start + 1..];
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        (digits > 0 && rest[digits..].starts_with(" more"))
            .then(|| format!("+{} more", &rest[..digits]))
    })
}

/// The cell where `less` starts on the TO-DO header's row, once `+N
/// more` expanded the drawer.
pub(super) fn header_less(stage: &Stage) -> Option<Position> {
    let header = cell_of(stage, "TO-DO")?;
    let mut text = String::new();
    let mut starts = Vec::new();
    for cell in stage.shell.shown_row(header.y).iter() {
        starts.push(text.len());
        text.push_str(cell.symbol());
    }
    let at = text.find(" less ")? + 1;
    let col = starts.partition_point(|&start| start < at);
    Some(Position::new(u16::try_from(col).unwrap(), header.y))
}

/// A left click on the cell at `at`, then a frame.
pub(super) fn click_at(stage: &mut Stage, at: Position) {
    stage.shell.pointer_moved(cell_point(stage, at.x, at.y));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
}

/// A left click on the cell where `needle` starts, then a frame.
pub(super) fn click_on(stage: &mut Stage, needle: &str) {
    let at = cell_of(stage, needle).unwrap_or_else(|| panic!("{needle} is drawn"));
    click_at(stage, at);
}

/// A left click on the cell under where `needle` starts, then a frame:
/// a MEMBERS row's second row, which opens its member, where a click on
/// its name opens its card instead.
pub(super) fn click_under(stage: &mut Stage, needle: &str) {
    let at = cell_of(stage, needle).unwrap_or_else(|| panic!("{needle} is drawn"));
    click_at(stage, Position::new(at.x, at.y + 1));
}

/// A record shown over the chat, as a click on its row shows it.
pub(super) fn record_over_the_chat() -> Stage {
    use aura_ui::events::{RecordStatus, RecordSummary};

    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([UiCommand::NewRecord(RecordSummary {
        seq: 60,
        timestamp: "06:16:19".to_string(),
        full_hash: "355d52f6".repeat(8),
        hash_suffix: String::new(),
        tx_kind: "Policy".to_string(),
        sender: "KERNEL".to_string(),
        message: "approved".to_string(),
        action_count: 0,
        effect_status: "-".to_string(),
        status: RecordStatus::Ok,
        info: String::new(),
        what: String::new(),
        group: String::new(),
        detail: String::new(),
        error_details: String::new(),
        tx_id: "a71e37b3".repeat(8),
        agent_id: String::new(),
        ts_ms: 0,
        policy: None,
    })]);
    stage.draw();
    assert!(!stage.chat().closable, "the chat's own tabs don't close");
    let records = {
        let tui = &stage.shell.tabs.front().tui;
        let pane = tui.pane_chrome().iter().find(|c| c.pane == Pane::Records);
        pane.expect("the records panel has a bar").area
    };
    let (left, width) = (usize::from(records.x), usize::from(records.width));
    let text = stage.shell.text();
    let rows: Vec<String> = text
        .lines()
        .skip(usize::from(records.y))
        .take(usize::from(records.height))
        .map(|line| line.chars().skip(left).take(width).collect())
        .collect();
    let row = rows
        .iter()
        .position(|cells| cells.contains("#60"))
        .unwrap_or_else(|| panic!("the record's row is drawn:\n{}", rows.join("\n")));
    let row = records.y + u16::try_from(row).expect("a grid row");
    let at = cell_point(&stage, records.x + records.width / 2, row);
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
    stage
}
