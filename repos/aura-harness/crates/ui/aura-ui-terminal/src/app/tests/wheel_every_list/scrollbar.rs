//! A panel's scrollbar drags its list the way the chat's does, over
//! every tab of every panel: a press on the thumb takes hold of it rather
//! than the row under it, and dragging it to the bottom of the track
//! shows the end of the list, moving no highlight and opening nothing.

use super::*;
use crate::app::PaneTab;
use crossterm::event::MouseButton;

/// Drag the scrollbar `tab` drew from its thumb at the top to the bottom
/// of its track, drawing a frame after, as a front end does. Returns what
/// went wrong, or `Ok(false)` for a tab whose rows fit, which draws none.
fn drag_to_the_end(
    app: &mut App,
    rx: &mut mpsc::Receiver<UiEvent>,
    tab: PaneTab,
    list: &List,
) -> Result<bool, String> {
    let name = &list.name;
    draw(app);
    while rx.try_recv().is_ok() {}
    let Some(bar) = app.panel_scrollbar(tab) else {
        return Ok(false);
    };
    let highlight = (list.highlight)(app);
    let shown = on_screen(app);
    let (column, top, bottom) = (bar.track.x, bar.track.y, bar.track.bottom() - 1);
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), column, top));
    if !app.scrollbar_held() {
        return Err(format!("{name}: a press on its thumb missed it"));
    }
    app.handle_mouse(mouse(
        MouseEventKind::Drag(MouseButton::Left),
        column,
        bottom,
    ));
    app.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), column, bottom));
    draw(app);
    let end = app
        .panel_scrollbar(tab)
        .ok_or(format!("{name}: its bar went"))?;
    // A list that scrolls by whole items may end past the last line
    // that fills its rows, as the wheel leaves it.
    if end.first < end.last {
        return Err(format!(
            "{name}: dragged to the bottom it shows row {} of {}",
            end.first, end.last
        ));
    }
    if app.selection().is_some() {
        return Err(format!("{name}: the drag selected text"));
    }
    if (list.highlight)(app) != highlight || on_screen(app) != shown {
        return Err(format!(
            "{name}: the drag moved the highlight or opened something"
        ));
    }
    let asked: Vec<UiEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    if asked.iter().any(|event| {
        matches!(
            event,
            UiEvent::SelectAgent(_) | UiEvent::FocusAgent(_) | UiEvent::OpenChannel(_)
        )
    }) {
        return Err(format!("{name}: the drag asked {asked:?}"));
    }
    Ok(true)
}

#[test]
fn every_panels_scrollbar_drags_its_list_to_the_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut failed = Vec::new();
    let mut dragged = Vec::new();
    let mut run =
        |(mut app, mut rx, list): (App, mpsc::Receiver<UiEvent>, List), tab| match drag_to_the_end(
            &mut app, &mut rx, tab, &list,
        ) {
            Ok(true) => dragged.push(list.name),
            Ok(false) => {}
            Err(why) => failed.push(why),
        };
    for tab in AgentsTab::ALL {
        let (mut app, rx) = app(false);
        let list = fill_agents(&mut app, tab);
        run((app, rx, list), PaneTab::Agents(tab));
    }
    for tab in RecordsTab::ALL {
        let (mut app, rx) = app(false);
        let list = fill_records(&mut app, tab);
        run((app, rx, list), PaneTab::Records(tab));
    }
    for channel in [false, true] {
        let icon = SidePanelTab::icon_tab(channel);
        for tab in SidePanelTab::tabs(channel).iter().copied().chain(icon) {
            let (mut app, rx) = app(channel);
            let mut list = fill_side(&mut app, tab, dir.path());
            list.name = format!("{} (channel open: {channel})", list.name);
            run((app, rx, list), PaneTab::Side(tab));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    for name in ["ChannelQueue", "Tasks", "Files", "Kernel", "Roster"] {
        assert!(
            dragged.iter().any(|dragged| dragged.starts_with(name)),
            "{name} has a scrollbar to drag: {dragged:?}"
        );
    }
}
