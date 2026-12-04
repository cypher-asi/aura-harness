use super::*;
use crate::app::AgentsTab;
use crate::events::{ChannelSummary, UiCommand};
use ratatui::backend::TestBackend;
use ratatui::style::Color;
use ratatui::Terminal;
use std::ops::Range;

/// The pitch of a 14 px font: 18 px cells, half a row more an item.
const DESKTOP: ListPitch = ListPitch { cell: 18, gap: 9 };

fn draw(app: &mut App, height: u16) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(120, height)).expect("backend");
    terminal
        .draw(|frame| crate::render(frame, app, &crate::Theme::default()))
        .expect("draw");
    terminal.backend().buffer().clone()
}

/// The app on CHANNELS with `count` channels, the last one highlighted.
fn many_channels(count: usize) -> App {
    let mut app = App::new();
    let channels = (0..count)
        .map(|n| ChannelSummary {
            id: format!("c{n}"),
            slug: format!("chan{n}"),
            ..ChannelSummary::default()
        })
        .collect();
    app.process_command(UiCommand::SetChannels(channels));
    app.set_agents_tab(AgentsTab::Channels);
    app.move_channel_highlight(isize::try_from(count).unwrap_or(0));
    app
}

#[test]
fn the_default_pitch_leaves_every_list_as_it_was() {
    let mut app = many_channels(40);
    let rows = Rect::new(2, 4, 30, 20);
    assert_eq!(app.list_rows(Rect::new(1, 3, 32, 22), rows), rows);
    draw(&mut app, 40);
    assert!(app.list_bands().is_empty(), "a terminal records no band");
}

#[test]
fn a_taller_pitch_fits_fewer_rows_from_the_top() {
    assert_eq!(DESKTOP.tall(1), 27, "a single-line row: 1.5 rows");
    assert_eq!(
        DESKTOP.tall(2),
        23,
        "each line of a two-line item: 2.5 rows an item"
    );
    assert_eq!(DESKTOP.fit(20, 1), 13);
    assert_eq!(DESKTOP.fit(20, 2), 14, "seven whole two-line items");
    assert_eq!(DESKTOP.fit(15, 2), 10, "never half an item");
    assert_eq!(DESKTOP.fit(1, 1), 1, "a row is never lost");
    assert_eq!(DESKTOP.fit(1, 2), 1);
    assert_eq!(DESKTOP.fit(0, 1), 0);
    assert_eq!(ListPitch::default().fit(20, 2), 20);

    let mut app = App::new();
    app.set_list_pitch(DESKTOP);
    let panel = Rect::new(1, 3, 32, 22);
    let shrunk = app.list_rows(panel, Rect::new(2, 4, 30, 20));
    assert_eq!(shrunk, Rect::new(2, 4, 30, 13));
    let band = &app.list_bands()[0];
    assert_eq!((band.columns.clone(), band.rows.clone()), (1..33, 4..24));
    assert_eq!((band.shown, band.tall), (13, 27));
    let items = app.list_items(panel, Rect::new(2, 4, 30, 20), 2);
    assert_eq!(items.height, 14);
    assert_eq!(
        (app.list_bands()[1].shown, app.list_bands()[1].tall),
        (14, 23)
    );
}

#[test]
fn a_band_whose_first_drawn_row_is_a_heading_leads_with_a_single_line_row() {
    let panel = Rect::new(1, 3, 32, 22);
    let mut app = App::new();
    app.set_list_pitch(DESKTOP);
    let rows = app.list_items(panel, Rect::new(2, 4, 30, 20), 4);
    assert_eq!(app.list_bands()[0].lead, None, "unshaped");
    app.shape_list_band(rows, vec![0, 5], None);
    let band = &app.list_bands()[0];
    assert_eq!((band.heads.as_slice(), band.lead), (&[0, 5][..], Some(27)));
    app.shape_list_band(rows, vec![4], None);
    assert_eq!(app.list_bands()[0].lead, None, "an item on top");

    // A flat band (a document's, or INFO's) leads the same way.
    let flat = Rect::new(40, 4, 30, 20);
    app.document_band(Rect::new(39, 3, 32, 22), flat);
    app.shape_list_band(flat, vec![0], None);
    let band = &app.list_bands()[1];
    assert_eq!((band.tall, band.lead), (18, Some(27)));
}

#[test]
fn channels_keep_their_highlight_in_the_rows_they_keep() {
    let mut app = many_channels(40);
    app.set_list_pitch(DESKTOP);
    let buffer = draw(&mut app, 40);
    let band = app
        .list_bands()
        .first()
        .cloned()
        .expect("CHANNELS is a band");
    let text = |y: u16| -> String {
        band.columns
            .clone()
            .map(|x| buffer[(x, y)].symbol().to_string())
            .collect()
    };
    let last_shown = band.rows.start + band.shown - 1;
    assert!(
        text(last_shown).contains("chan39"),
        "{:?}",
        text(last_shown)
    );
    for y in band.rows.start + band.shown..band.rows.end {
        let inside = text(y);
        let inside = inside.trim_matches(|c| c == '│' || c == ' ');
        assert!(
            inside.is_empty(),
            "the rows under the list are blank: {inside:?}"
        );
    }
    assert_eq!(band.row(band.rows.start).len(), band.columns.len());
}

#[test]
fn what_is_drawn_over_a_band_is_recorded_as_covered() {
    let area = Rect::new(0, 0, 10, 4);
    let mut buffer = Buffer::empty(area);
    let mut band = ListBand::new(2..8, 1..3, (1, 27));
    band.capture(&buffer);
    band.cover(&buffer);
    assert!(band.covered(1).next().is_none(), "nothing drawn over it");

    // A menu over columns 4 to 9 of row 2, past the band's right edge.
    for x in 4..10 {
        if let Some(cell) = buffer.cell_mut((x, 2)) {
            cell.set_symbol("m").set_bg(Color::Blue);
        }
    }
    band.cover(&buffer);
    let covered: Vec<Range<u16>> = band.covered(2).collect();
    assert_eq!(covered.len(), 1);
    assert_eq!(covered[0], 4..8);
    assert!(band.is_covered(5, 2));
    assert!(!band.is_covered(3, 2));
    assert!(!band.is_covered(5, 1));
    assert_eq!(
        band.row(2)[3].symbol(),
        " ",
        "the copy keeps what was under"
    );
}

#[test]
fn an_area_drawn_over_is_covered_where_its_cells_match_the_lists() {
    let mut buffer = Buffer::empty(Rect::new(0, 0, 10, 5));
    let mut band = ListBand::new(2..8, 1..4, (2, 27));
    band.capture(&buffer);
    // A menu over columns 4 and 5 of row 3, then a notice's blank box
    // from column 5 of rows 2 and 3 on, past the band's right edge.
    for x in 4..6 {
        if let Some(cell) = buffer.cell_mut((x, 3)) {
            cell.set_symbol("m");
        }
    }
    band.cover(&buffer);
    band.cover_area(Rect::new(5, 2, 5, 3));
    let spans = |y| {
        band.covered(y)
            .map(|span| (span.start, span.end))
            .collect::<Vec<_>>()
    };
    assert!(spans(1).is_empty(), "the row above it");
    assert_eq!(spans(2), [(5, 8)], "the band's columns");
    assert_eq!(spans(3), [(4, 8)], "one span with the menu's");
    assert!(band.is_covered(7, 2));
    assert!(!band.is_covered(4, 2));
}

#[test]
fn channels_band_knows_its_group_heading_and_its_pinned_row() {
    let mut app = many_channels(4);
    app.set_list_pitch(DESKTOP);
    let id = app.add_channel_group().expect("a group");
    assert!(app.move_channel_to_group("c2", Some(&id)));
    let buffer = draw(&mut app, 40);
    let band = app
        .list_bands()
        .first()
        .cloned()
        .expect("CHANNELS is a band");
    assert_eq!((band.tall, band.single), (27, 27), "one line for all");
    assert!(band.pinned, "+ New channel is right under the band");
    assert_eq!(band.kept_rows(), band.rows.start..band.rows.end + 1);
    let text = |y: u16| -> String {
        band.columns
            .clone()
            .map(|x| buffer[(x, y)].symbol().to_string())
            .collect()
    };
    assert!(
        text(band.rows.end).contains("New channel"),
        "{:?}",
        text(band.rows.end)
    );
    assert_eq!(band.heads.len(), 1, "{:?}", band.heads);
    let head = band.rows.start + band.heads[0];
    assert!(text(head).contains("NEW GROUP"), "{:?}", text(head));
    assert_eq!(
        band.row(band.rows.end).len(),
        band.columns.len(),
        "the pinned row is kept"
    );
}

#[test]
fn a_two_line_band_draws_its_headings_a_single_line_tall() {
    let mut app = App::new();
    app.set_list_pitch(DESKTOP);
    let panel = Rect::new(1, 3, 32, 22);
    let rows = app.list_items(panel, Rect::new(2, 4, 30, 20), 2);
    app.shape_list_band(rows, vec![0, 3, 40], Some(Rect::new(2, 24, 30, 1)));
    let band = &app.list_bands()[0];
    assert_eq!((band.tall, band.single), (23, 27));
    assert_eq!(band.heads, [0, 3], "only heads among the drawn rows");
    assert!(band.pinned);
    app.shape_list_band(rows, Vec::new(), Some(Rect::new(2, 26, 30, 1)));
    assert!(!app.list_bands()[0].pinned, "not right under the band");
}
