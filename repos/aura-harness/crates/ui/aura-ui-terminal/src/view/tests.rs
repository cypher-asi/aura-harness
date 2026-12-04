use super::*;
use crate::components::{StatusIcon, ICON_MARK};
use crate::design::NAME_COLUMN;
use ratatui::style::{Color, Modifier};

fn item(name: &str, state: CellState) -> ListItem {
    ListItem {
        depth: 1,
        detail: Some("ran the suite".into()),
        end: Some(RowEnd::Text("#12".into())),
        ..ListItem::new(
            state,
            StatusIcon::new("✓", Theme::cyber().colors.success),
            name,
        )
    }
}

fn items(names: &[&str]) -> Vec<ListRow> {
    names
        .iter()
        .map(|name| ListRow::Item(item(name, CellState::Normal)))
        .collect()
}

fn text(line: &Line<'_>) -> String {
    line.spans.iter().map(|span| &*span.content).collect()
}

#[test]
fn an_item_is_a_list_row_and_the_note_follows_a_blank_row() {
    let theme = Theme::cyber();
    let list = ListView {
        rows: vec![
            ListRow::Item(item("Read the file", CellState::Normal)),
            ListRow::Item(item("Fix the parser", CellState::Selected)),
        ],
        total: 2,
        note: Some("No agents joined yet.".into()),
        ..ListView::default()
    };
    let lines = list.lines(40, &theme);
    assert_eq!(lines.len(), 4);
    assert!(text(&lines[0]).starts_with("   ✓  Read the file  ran the suite"));
    assert!(text(&lines[0]).ends_with(" #12 "), "{:?}", text(&lines[0]));
    assert_eq!(text(&lines[2]), "");
    assert_eq!(text(&lines[3]), "  No agents joined yet.");
    let fill = |line: &Line<'_>| line.spans[0].style.bg;
    assert_eq!(fill(&lines[0]), None);
    assert_eq!(fill(&lines[1]), Some(theme.colors.selection));
}

#[test]
fn an_empty_list_says_so_on_its_first_row_and_nothing_else() {
    let theme = Theme::cyber();
    let empty = ListView {
        empty: Some("No channels yet.".into()),
        note: Some("Waiting.".into()),
        ..ListView::default()
    };
    let texts: Vec<String> = empty.lines(30, &theme).iter().map(text).collect();
    assert_eq!(texts, ["  No channels yet."]);
    let listed = ListView {
        rows: items(&["zode"]),
        ..empty
    };
    assert!(text(&listed.lines(30, &theme)[0]).contains("zode"));
}

#[test]
fn a_heading_is_in_capitals_where_the_names_are() {
    let theme = Theme::cyber();
    let heading = ListRow::Heading(ListHeading::plain("Yesterday"));
    assert_eq!(
        text(&heading.line(30, &theme)).trim_end(),
        format!("{:NAME_COLUMN$}YESTERDAY", "")
    );
    assert_eq!(heading.item(), None);
}

#[test]
fn the_row_above_the_drop_edge_is_underlined_by_its_index_in_the_list() {
    let theme = Theme::cyber();
    let list = ListView {
        rows: items(&["four", "five", "six"]),
        first: 4,
        total: 7,
        drop: Some(DropLine::Under(5)),
        ..ListView::default()
    };
    let marked: Vec<bool> = list
        .lines(30, &theme)
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .all(|span| span.style.add_modifier.contains(Modifier::UNDERLINED))
        })
        .collect();
    assert_eq!(marked, [false, true, false]);
}

#[test]
fn a_code_ends_its_row_and_a_tree_item_hangs_from_its_guides() {
    let theme = Theme::cyber();
    let muted = theme.colors.muted;
    let coded = ListItem {
        end: Some(RowEnd::Code {
            code: Some("REV".into()),
            column: 3,
        }),
        ..ListItem::new(CellState::Normal, StatusIcon::new("@", muted), "reviewer")
    };
    assert!(text(&coded.line(30, &theme)).ends_with(" REV "));
    let spawn = ListItem {
        depth: 1,
        guides: Some("└".into()),
        end: Some(RowEnd::Text("2d".into())),
        ..ListItem::new(CellState::Normal, StatusIcon::new("", muted), "reviewer #1")
    };
    let row = text(&spawn.line(30, &theme));
    assert!(row.contains("└── reviewer #1"), "{row:?}");
    assert!(row.trim_end().ends_with("2d"), "{row:?}");
}

#[test]
fn a_record_keeps_kernels_columns_and_fills_its_row_when_hovered() {
    let theme = Theme::cyber();
    let record = |state, what: Option<(&str, &str)>| {
        ListRow::Record(RecordRow {
            state,
            seq: 7,
            status: RecordStatus::Error,
            kind: "ToolCall".into(),
            what: what.map(|(what, group)| (what.into(), group.into())),
            detail: "src/lib.rs".into(),
        })
    };
    let hovered = record(CellState::Hovered, Some(("failed", "fs"))).line(60, &theme);
    assert_eq!(
        text(&hovered).trim_end(),
        " #7   ✗ TOOLCALL FAILED      FS      src/lib.rs"
    );
    assert_eq!(text(&hovered).chars().count(), 60, "filled to its end");
    let hover = Some(theme.colors.surface_hover);
    assert!(hovered.spans.iter().all(|span| span.style.bg == hover));

    let shown = record(CellState::Selected, None).line(60, &theme);
    assert_eq!(text(&shown), " #7   ✗ TOOLCALL src/lib.rs");
    assert_eq!(shown.spans[1].style.fg, Some(theme.colors.primary));
    assert!(shown.spans.iter().all(|span| span.style.bg.is_none()));
    assert_eq!(record(CellState::Normal, None).item(), None);
}

#[test]
fn the_pinned_item_is_drawn_apart_from_the_rows() {
    let theme = Theme::cyber();
    let list = ListView {
        pinned: Some(ListItem::new(
            CellState::Normal,
            StatusIcon::new("+", theme.colors.muted),
            "New channel",
        )),
        ..ListView::default()
    };
    assert!(list.lines(30, &theme).is_empty());
    let pinned = text(&list.pinned_line(30, &theme).expect("an item pinned"));
    assert!(pinned.trim_start().starts_with('+'), "{pinned:?}");
    assert!(pinned.contains("New channel"), "{pinned:?}");
}

#[test]
fn a_drawn_view_keeps_the_grid_columns_and_takes_out_its_names() {
    let theme = Theme::cyber();
    let view = PaneView {
        tab: PaneTab::Side(crate::SidePanelTab::Trace),
        panel: Rect::new(4, 2, 32, 8),
        rows: Rect::new(5, 3, 30, 3),
        pinned: None,
        body: BodyView::List(Box::new(ListView {
            rows: vec![ListRow::Item(item("Read the file", CellState::Normal))],
            total: 1,
            ..ListView::default()
        })),
    };
    let (buffer, runs) = view.draw(40, &theme);
    assert_eq!(buffer.area, Rect::new(0, 0, 40, 3));
    let row: String = (0..40).map(|x| buffer[(x, 0)].symbol()).collect();
    assert!(row.starts_with("        ✓  Read the file  ran"), "{row:?}");
    assert!(row.ends_with(" #12      "), "{row:?}");
    let name = runs.first().expect("the name is in the content face");
    assert_eq!((name.y, name.x), (0, 11));
    assert!((0..40).all(|x| buffer[(x, 0)].underline_color != crate::components::CONTENT_MARK));
}

#[test]
fn a_drawn_document_starts_at_its_first_line_inside_the_side_padding() {
    use crate::components::{Info, Value};

    let theme = Theme::cyber();
    let mut info = Info::new(26, &theme).side_panel();
    info.section("MACHINE", None);
    info.fact("Region", "fra", Value::Plain);
    info.fact("Size", "4 vCPU", Value::Plain);
    let view = PaneView {
        tab: PaneTab::Side(crate::SidePanelTab::Host),
        panel: Rect::new(4, 2, 32, 8),
        rows: Rect::new(5, 3, 30, 2),
        pinned: None,
        body: BodyView::Document(DocView {
            doc: info.into_doc(),
            first: 1,
        }),
    };
    let (buffer, _) = view.draw(40, &theme);
    let row = |y| (0..40).map(|x| buffer[(x, y)].symbol()).collect::<String>();
    assert_eq!(row(0), format!("{:7}{:33}", "", "  Region    fra"));
    assert_eq!(row(1).trim(), "Size      4 vCPU");
    assert!(view.list().is_none());
    assert_eq!(view.document().map(|doc| doc.first), Some(1));
}

/// An item with a row under its name, as a channel's MEMBERS draws one.
fn two_line(name: &str) -> ListRow {
    let mut row = item(name, CellState::Normal);
    row.second = Some(SecondRow {
        guides: String::new(),
        text: "Idle".into(),
        color: Theme::cyber().colors.muted,
    });
    ListRow::Item(row)
}

#[test]
fn heading_lines_count_each_rows_lines_and_keep_to_the_rows_on_screen() {
    let theme = Theme::cyber();
    let list = ListView {
        rows: vec![
            ListRow::Heading(ListHeading::foldable("Active", true)),
            two_line("coordinator"),
            ListRow::Blank,
            ListRow::Heading(ListHeading::plain("Archived").with_gap(HeadingGap::Above)),
            two_line("reviewer"),
            ListRow::Heading(ListHeading::foldable("Yesterday", false)),
        ],
        total: 6,
        ..ListView::default()
    };
    // ACTIVE, two lines, a blank, a gap row then ARCHIVED, two more lines.
    assert_eq!(list.heading_lines(20), vec![0, 5, 8]);
    assert_eq!(list.heading_lines(8), vec![0, 5], "off screen is left out");
    let lines = list.lines(40, &theme);
    for k in list.heading_lines(20) {
        let line = text(&lines[usize::from(k)]);
        assert!(
            line.contains("ACTIVE") || line.contains("ARCHIVED") || line.contains("YESTERDAY"),
            "{line:?}"
        );
    }
    let heights: usize = list.rows.iter().map(ListRow::height).sum();
    assert_eq!(heights, lines.len(), "heights count the lines drawn");
}

#[test]
fn fold_rows_are_the_foldable_headings_and_the_items_with_the_fold_chevron() {
    let theme = Theme::cyber();
    let mut folder = item("src", CellState::Normal);
    folder.icon = crate::components::fold_chevron(false, true, &theme);
    let list = ListView {
        rows: vec![
            ListRow::Heading(ListHeading::foldable("Active", true)),
            two_line("coordinator"),
            ListRow::Heading(ListHeading::plain("Plain")),
            ListRow::Item(folder),
            ListRow::Heading(ListHeading::foldable("Yesterday", false).with_gap(HeadingGap::Above)),
        ],
        total: 5,
        ..ListView::default()
    };
    let row = |line, label: &str, open| crate::FoldRow {
        line,
        label: label.to_owned(),
        open,
        lines: 1,
    };
    assert_eq!(
        list.fold_rows(20),
        vec![
            row(0, "Active", true),
            row(4, "src", false),
            row(6, "Yesterday", false)
        ],
        "a plain heading folds nothing; a gap row comes before the title"
    );
    assert_eq!(list.fold_rows(5).len(), 2, "off screen is left out");
}

/// A row of PROJECTS: a heading item under `icon`, padded to the icon
/// column as the icon column pads a one-column glyph.
fn project(name: &str, icon: Icon, hosted: bool) -> ListRow {
    let mut row = item(name, CellState::Normal);
    row.heading = true;
    row.icon = StatusIcon::new(&format!("{} ", icon.glyph(hosted)), Color::Gray);
    ListRow::Item(row)
}

/// A row with `badge` after its name, as BENCH's arrow.
fn badged(name: &str, badge: &str) -> ListRow {
    let mut row = item(name, CellState::Normal);
    let badge = crate::components::RowBadge::shape(badge, Color::Gray);
    row.badge = Some(ItemBadge::from_row(badge));
    ListRow::Item(row)
}

/// A row whose icon is `glyph`, heading the rows under it or not.
fn iconed(name: &str, glyph: &str, heading: bool) -> ListRow {
    let mut row = item(name, CellState::Normal);
    row.heading = heading;
    row.icon = StatusIcon::new(glyph, Color::Gray);
    ListRow::Item(row)
}

#[test]
fn a_project_folds_by_its_folder_and_a_benchmark_by_its_arrow() {
    let padded = format!("{} ", Icon::FoldClosed.glyph(true));
    let list = ListView {
        rows: vec![
            iconed("Agent a0", &padded, false),
            project("AURA", Icon::FolderOpen, true),
            project("ZODE", Icon::Folder, false),
            iconed("BUSY", "⠋", true),
            iconed("notes", Icon::FolderOpen.glyph(true), false),
            badged("speed", " ▾"),
            badged("tokens", " ▸"),
            badged("plan", "(P)"),
        ],
        total: 8,
        ..ListView::default()
    };
    let folds: Vec<(String, bool)> = (list.fold_rows(20).into_iter())
        .map(|fold| (fold.label, fold.open))
        .collect();
    let want = [
        ("Agent a0", false),
        ("AURA", true),
        ("ZODE", false),
        ("BUSY", false),
        ("speed", true),
        ("tokens", false),
    ];
    let want: Vec<(String, bool)> = want.iter().map(|(l, o)| ((*l).to_owned(), *o)).collect();
    assert_eq!(
        folds, want,
        "a folder on a row that heads nothing and another badge fold nothing"
    );
}

#[test]
fn a_two_line_row_is_clicked_on_either_line() {
    let mut two = two_line("latency");
    let badge = badged("latency", " ▾")
        .item()
        .and_then(|item| item.badge.clone());
    if let ListRow::Item(item) = &mut two {
        item.badge = badge;
    }
    let list = ListView {
        rows: vec![ListRow::Heading(ListHeading::foldable("Active", true)), two],
        total: 2,
        ..ListView::default()
    };
    let lines: Vec<u16> = list.fold_rows(20).iter().map(|fold| fold.lines).collect();
    assert_eq!(
        lines,
        [1, 2],
        "a heading's title is one line; an item all of its own"
    );
}

#[test]
fn a_hosted_items_one_column_icon_is_marked_and_a_terminals_is_not() {
    let theme = Theme::cyber();
    let list = |icons: bool| {
        ListView {
            rows: items(&["zode"]),
            total: 1,
            ..ListView::default()
        }
        .with_icons(icons)
        .lines(30, &theme)
    };
    let icon = |lines: &[Line<'static>]| lines[0].spans[1].clone();
    let hosted = list(true);
    assert_eq!(icon(&hosted).content, "✓");
    assert_eq!(icon(&hosted).style.underline_color, Some(ICON_MARK));
    assert_ne!(icon(&list(false)).style.underline_color, Some(ICON_MARK));
}
