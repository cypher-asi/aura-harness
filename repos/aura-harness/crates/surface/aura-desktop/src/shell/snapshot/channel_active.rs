//! A CHANNELS row ends in how many of its agents are at work, painted
//! from its view, and the pointer on that count opens the card of them:
//! drawn by the terminal UI over the chat, painted from the grid with the
//! icons as Carbon outlines, and gone once the pointer leaves the count
//! or the window.

use super::fixtures::seed;
use super::panels::{list_of, on_row, same_both_ways, view_of};
use crate::geom::Point;
use crate::shell::tests::{stage, Stage};
use aura_ui::events::{AgentSummary, ChannelSummary, UiCommand};
use aura_ui::icon::Icon;
use aura_ui::popup::PopupEdge;
use aura_ui::workspace::WorkspaceView;
use aura_ui_terminal::view::{ListRow, RowEnd};
use aura_ui_terminal::{AgentsTab, PaneTab};

const CHANNELS: PaneTab = PaneTab::Agents(AgentsTab::Channels);

fn member(id: &str, code: &str, title: &str, running: bool) -> AgentSummary {
    AgentSummary {
        id: id.into(),
        name: format!("{code}: {title}"),
        code: Some(code.into()),
        title: Some(title.into()),
        running,
        workspace: Some(WorkspaceView {
            repo: Some("cypher-asi/aura-harness".into()),
            branch: Some(format!("aura/{id}-branch")),
            folder: Some("/srv/code/aura-harness".into()),
        }),
        ..AgentSummary::default()
    }
}

/// `#docs`, idle and open, then `#zode` with `running` of its three
/// members at work.
fn channels(running: [bool; 3]) -> UiCommand {
    UiCommand::SetChannels(vec![
        ChannelSummary {
            id: "c2".into(),
            slug: "docs".into(),
            coordinator_id: "dc".into(),
            ..ChannelSummary::default()
        },
        ChannelSummary {
            id: "c1".into(),
            slug: "zode".into(),
            coordinator_id: "co".into(),
            members: vec![
                member("m1", "RUS431", "VM login token issue", running[0]),
                member("m2", "RUS429", "Open chats by name", running[1]),
                member("m3", "RUS422", "HISTORY flash", running[2]),
            ],
            ..ChannelSummary::default()
        },
    ])
}

/// What the `k`th item of CHANNELS ends in.
fn end_of(h: &Stage, k: usize) -> Option<RowEnd> {
    let list = list_of(h, CHANNELS);
    let items: Vec<_> = list.rows.iter().filter_map(ListRow::item).collect();
    items.get(k).and_then(|item| item.end.clone())
}

/// The window point on the count at the right end of the `k`th row.
fn on_count(h: &Stage, k: u16) -> Point {
    let view = view_of(h, CHANNELS);
    let row = on_row(h, CHANNELS, k);
    let cell = h.shell.metrics.cell;
    let origin = h.shell.metrics.origin(h.shell.grid_area(), h.shell.cols);
    let x = origin.x + (f32::from(view.rows.right()) - 1.5) * cell.width;
    Point::new(x, row.y)
}

/// Whether the window shows `symbol` in a cell of the grid.
fn grid_has(h: &Stage, symbol: &str) -> bool {
    (0..h.shell.rows).any(|y| {
        h.shell
            .shown_row(y)
            .iter()
            .any(|cell| cell.symbol() == symbol)
    })
}

/// Whether the window shows `text` along a row of the grid.
fn grid_says(h: &Stage, text: &str) -> bool {
    (0..h.shell.rows).any(|y| row_text(h, y).contains(text))
}

/// The symbols of grid row `y` as the window shows it, side by side.
fn row_text(h: &Stage, y: u16) -> String {
    h.shell
        .shown_row(y)
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

fn card_open(h: &Stage) -> bool {
    grid_has(h, &Icon::Branch.codepoint().to_string())
}

#[test]
fn a_channel_row_ends_in_its_count_of_agents_at_work_from_its_view() {
    let mut h = stage();
    seed(&mut h);
    h.apply([channels([true, true, false])]);
    h.shell.tabs.front_mut().tui.select_pane_tab(CHANNELS);
    h.shell.frame(h.now);
    assert_eq!(end_of(&h, 0), None, "an idle channel has no count");
    assert_eq!(end_of(&h, 1), Some(RowEnd::Text("2".into())));
    same_both_ways("channels-active-count", &mut h);

    h.apply([channels([false, false, true])]);
    h.shell.frame(h.now);
    assert_eq!(end_of(&h, 1), Some(RowEnd::Text("1".into())));
    h.apply([channels([false; 3])]);
    h.shell.frame(h.now);
    assert_eq!(end_of(&h, 1), None, "hidden at 0");
}

#[test]
fn the_pointer_on_the_count_opens_the_card_and_leaving_closes_it() {
    let mut h = stage();
    seed(&mut h);
    h.apply([channels([true, false, true])]);
    h.shell.tabs.front_mut().tui.select_pane_tab(CHANNELS);
    h.shell.frame(h.now);
    assert!(!card_open(&h), "closed at rest");

    h.shell.pointer_moved(on_count(&h, 1));
    h.shell.frame(h.now);
    assert!(card_open(&h), "the card opened");
    // Its icons are the hosted codepoints, drawn as Carbon outlines.
    assert!(grid_has(&h, &Icon::Folder.codepoint().to_string()));
    // Its frame is the popup's hosted edge, painted as one outer border.
    assert!(grid_has(&h, PopupEdge::TopLeft.hosted()));
    assert!(!grid_has(&h, "╭"), "no rounded box characters");
    for text in [
        "VM login token issue",
        "HISTORY flash",
        "cypher-asi/aura-harness",
        "aura/m1-branch",
        "aura/m3-branch",
        "/srv/code/aura-harness",
        "Local",
        "2 agents",
    ] {
        assert!(grid_says(&h, text), "no {text:?} in the card");
    }
    let place = (0..h.shell.rows)
        .filter(|&y| row_text(&h, y).contains("/srv/code/aura-harness"))
        .count();
    assert_eq!(place, 1, "the shared folder is shown once");
    assert!(
        !grid_says(&h, "aura/m2-branch"),
        "an idle member is left out"
    );
    same_both_ways("channels-active-card", &mut h);

    // Onto the slug: the card closes.
    h.shell.pointer_moved(on_row(&h, CHANNELS, 1));
    h.shell.frame(h.now);
    assert!(!card_open(&h));

    // Back on the count, then out of the window.
    h.shell.pointer_moved(on_count(&h, 1));
    h.shell.frame(h.now);
    assert!(card_open(&h));
    h.shell.pointer_left();
    h.shell.frame(h.now);
    assert!(!card_open(&h), "leaving the window closes it");

    // The count dropping to 0 under a still pointer closes it too.
    h.shell.pointer_moved(on_count(&h, 1));
    h.shell.frame(h.now);
    assert!(card_open(&h));
    h.apply([channels([false; 3])]);
    h.shell.frame(h.now);
    assert!(!card_open(&h));
    assert_eq!(end_of(&h, 1), None);
}
