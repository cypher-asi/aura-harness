use super::*;
use crate::geom::Size;

#[test]
fn the_window_edges_resize_it() {
    use ResizeDirection::{East, North, NorthWest, SouthEast, SouthWest};
    let size = Size::new(800.0, 600.0);
    let at = |x, y| edge(size, Point::new(x, y), 1.0);
    assert_eq!(at(400.0, 2.0), Some(North));
    assert_eq!(at(798.0, 300.0), Some(East));
    assert_eq!(at(2.0, 2.0), Some(NorthWest));
    assert_eq!(at(10.0, 2.0), Some(NorthWest), "near the corner");
    assert_eq!(at(2.0, 590.0), Some(SouthWest));
    assert_eq!(at(799.0, 599.0), Some(SouthEast));
    assert_eq!(at(400.0, 300.0), None);
    assert_eq!(at(400.0, 10.0), None, "the tab bar below the band");
    // Twice the pixels, twice the band.
    assert_eq!(edge(size, Point::new(400.0, 10.0), 2.0), Some(North));
}

#[test]
fn the_edges_resize_the_window_and_show_it() {
    let mut stage = stage();
    stage.draw();
    stage
        .shell
        .pointer_moved(Point::new(WINDOW.width - 2.0, 400.0));
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::EwResize);
    stage.shell.button(MouseButton::Left, true, stage.now);
    assert_eq!(
        stage.shell.take_effects(),
        [Effect::Resize(ResizeDirection::East)]
    );
    stage
        .shell
        .pointer_moved(Point::new(3.0, WINDOW.height - 3.0));
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::NeswResize);
    stage.shell.pointer_moved(Point::new(400.0, 400.0));
    let inside = stage.shell.cursor_icon();
    assert!(
        !matches!(
            inside,
            CursorIcon::EwResize
                | CursorIcon::NsResize
                | CursorIcon::NeswResize
                | CursorIcon::NwseResize
        ),
        "no resize arrow inside: {inside:?}"
    );
    stage.shell.pointer_left();
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Default);
}

#[test]
fn the_tab_bar_moves_and_maximizes_the_window() {
    let mut stage = stage();
    stage.draw();
    // Between the `+` box and the title.
    let plus = stage.shell.bar.spot(Hit::New).expect("the boxes");
    let empty = Point::new(plus.x + 40.0, plus.y);
    stage.shell.pointer_moved(empty);
    assert_eq!(stage.shell.bar.hover(), None, "nothing is there");
    stage.shell.button(MouseButton::Left, true, stage.now);
    assert_eq!(stage.shell.take_effects(), [Effect::Drag]);

    stage.now += Duration::from_millis(200);
    stage.shell.button(MouseButton::Left, true, stage.now);
    assert_eq!(stage.shell.take_effects(), [Effect::ToggleMaximize]);
    // The third press of three is the first of the next pair.
    stage.now += Duration::from_millis(200);
    stage.shell.button(MouseButton::Left, true, stage.now);
    assert_eq!(stage.shell.take_effects(), [Effect::Drag]);
    stage.now += Duration::from_secs(1);
    stage.shell.button(MouseButton::Left, true, stage.now);
    assert_eq!(stage.shell.take_effects(), [Effect::Drag], "too late");

    stage.click(Hit::Minimize, MouseButton::Left);
    assert_eq!(stage.shell.take_effects(), [Effect::Minimize]);
    stage.click(Hit::Maximize, MouseButton::Left);
    assert_eq!(stage.shell.take_effects(), [Effect::ToggleMaximize]);
}

#[test]
fn the_power_box_ends_the_bar_where_the_close_box_was() {
    let mut stage = stage();
    stage.draw();
    let spot = |hit| stage.shell.bar.spot(hit).expect("the window boxes");
    let (minimize, maximize, power) = (spot(Hit::Minimize), spot(Hit::Maximize), spot(Hit::Power));
    let step = maximize.x - minimize.x;
    assert!(
        (power.x - maximize.x - step).abs() <= 1.0,
        "evenly spaced, no gap: {minimize:?} {maximize:?} {power:?}"
    );
    let mut x = power.x;
    while x < WINDOW.width {
        stage.shell.pointer_moved(Point::new(x, power.y));
        let hover = stage.shell.bar.hover();
        assert!(
            matches!(hover, None | Some(Hit::Power)),
            "only power right of maximize, at {x}: {hover:?}"
        );
        x += 1.0;
    }
}

#[test]
fn hovering_a_box_lights_it_and_asks_for_a_frame() {
    let mut stage = stage();
    let plain = stage.pixels();
    let at = stage.shell.bar.spot(Hit::Maximize).expect("the box");
    stage.shell.pointer_moved(at);
    assert_eq!(stage.shell.bar.hover(), Some(Hit::Maximize));
    assert!(stage.shell.dirty());
    let lit = stage.pixels();
    assert!(plain != lit);

    stage.shell.pointer_moved(Point::new(at.x + 1.0, at.y));
    assert!(!stage.shell.dirty(), "still on it: nothing new to draw");
    stage.shell.pointer_left();
    assert!(stage.shell.dirty());
    assert!(plain == stage.pixels());
}

#[test]
fn the_hamburger_box_left_of_the_window_boxes_hides_and_shows_the_right_column() {
    let mut stage = stage();
    stage.draw();
    let minimize = stage
        .shell
        .bar
        .spot(Hit::Minimize)
        .expect("the window boxes");
    let toggle = stage
        .shell
        .bar
        .spot(Hit::SideToggle)
        .expect("the hamburger box");
    assert!(toggle.x < minimize.x, "{toggle:?} {minimize:?}");
    assert!((toggle.y - minimize.y).abs() < f32::EPSILON, "on the bar");

    stage.shell.pointer_moved(toggle);
    assert_eq!(stage.shell.bar.hover(), Some(Hit::SideToggle));
    assert!(stage.shell.tabs.front().tui.side_column_shown());
    stage.click(Hit::SideToggle, MouseButton::Left);
    assert!(!stage.shell.tabs.front().tui.side_column_shown());
    assert_eq!(
        stage.shell.bar.spot(Hit::SideToggle),
        Some(toggle),
        "it stays put"
    );

    stage.click(Hit::SideToggle, MouseButton::Left);
    assert!(stage.shell.tabs.front().tui.side_column_shown());
}

#[test]
fn the_bar_shows_aura_and_no_status_and_the_grid_has_no_header_row() {
    let mut stage = stage();
    stage.seed(false);
    stage.draw();
    let labels = stage.shell.bar.labels();
    assert_eq!(
        labels.first().map(String::as_str),
        Some("AURA"),
        "{labels:?}"
    );
    assert!(
        labels
            .iter()
            .all(|label| !label.contains('●') && !label.contains('○')),
        "no API dot in the bar: {labels:?}"
    );
    let screen = stage.shell.text();
    assert!(!screen.contains("AURA CLI"), "{screen}");
    let first = screen.lines().next().unwrap_or_default();
    assert!(first.trim_start().starts_with('┌'), "{first:?}");
}

#[test]
fn the_model_its_thinking_and_the_accounts_slug_show_in_the_status_line_only() {
    use aura_ui::events::{ModelOptionView, UiCommand};

    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([UiCommand::SetModels {
        options: vec![ModelOptionView {
            id: "claude/claude-sonnet-4-6".into(),
            label: "Claude Sonnet 4.6".into(),
            local: false,
            installed: true,
            group: "Claude plan".into(),
            provider: Some("claude".into()),
            available: true,
            context_window: None,
        }],
        current: "claude/claude-sonnet-4-6".into(),
        route: None,
        user: Some("alice".into()),
        account: None,
        linked: Vec::new(),
        plans: vec!["Claude Max 20x".into(), "OpenRouter".into()],
        thinking: None,
    }]);
    stage.draw();
    let labels = stage.shell.bar.labels().join(" ");
    for gone in ["Sonnet", "auto", "CM", "●"] {
        assert!(!labels.contains(gone), "{gone} in the bar: {labels:?}");
    }
    let screen = stage.shell.text();
    let footer = screen
        .lines()
        .rev()
        .find(|row| row.contains("Sonnet 4.6"))
        .unwrap_or_else(|| panic!("no status line in:\n{screen}"));
    assert!(footer.contains("Sonnet 4.6 · auto · CM"), "{footer:?}");
    let lower = footer.to_lowercase();
    for label in ["claude max", "openrouter", "alice"] {
        assert!(!lower.contains(label), "{label} in {footer:?}");
    }
}

#[test]
fn tabs_open_switch_and_close_from_the_bar() {
    let mut stage = stage();
    stage.seed(false);
    stage.draw();
    let _ = stage.asked();

    stage.click(Hit::New, MouseButton::Left);
    assert!(stage.asked().is_empty(), "nothing until a folder is picked");
    stage.pick_folder();
    assert_eq!(stage.shell.tabs.len(), 1, "the tab opens with its project");
    stage.created("a3", "agent03");
    assert_eq!(stage.shell.tabs.len(), 2);
    assert_eq!(stage.shell.tabs.front_index(), 1);
    let _ = stage.asked();

    stage.click(Hit::Tab(0), MouseButton::Left);
    assert_eq!(stage.asked(), [r#"FocusAgent("a1")"#]);
    assert_eq!(stage.shell.tabs.front_index(), 0);

    stage.click(Hit::Tab(1), MouseButton::Middle);
    assert_eq!(stage.shell.tabs.len(), 1);
    assert!(stage.shell.take_effects().is_empty());
}

#[test]
fn panel_tabs_and_dividers_belong_to_the_window() {
    let mut stage = stage();
    stage.seed(false);
    stage.draw();
    assert!(
        !stage.shell.text().contains("TERMINAL"),
        "tab labels are drawn, not cells"
    );

    let terminal = PaneTab::Chat(ChatTab::Terminal);
    let tab = stage.shell.chrome.spot(terminal).expect("the tab is drawn");
    stage.shell.pointer_moved(Point::new(
        tab.x,
        tab.y + tab_bar::height(&stage.shell.metrics),
    ));
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer);
    stage.drag(tab, tab);
    assert_eq!(stage.shell.tabs.front().tui.chat_tab(), ChatTab::Terminal);
    assert_eq!(stage.chat().active, Some(terminal));

    let before = stage.chat().area;
    let band = stage
        .shell
        .chrome
        .band(Divider::Agents)
        .expect("agents beside the chat");
    let cell = stage.shell.metrics.cell.width;
    stage.shell.pointer_moved(Point::new(
        band.x,
        band.y + tab_bar::height(&stage.shell.metrics),
    ));
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::EwResize);
    stage.drag(band, Point::new(band.x + 10.0 * cell, band.y));
    let after = stage.chat().area;
    assert_eq!(after.right(), before.right());
    assert_eq!(after.x, before.x + 10, "{before:?} → {after:?}");
}

#[test]
fn clicking_a_panel_tab_swipes_its_accent_frame_by_frame_until_it_rests() {
    use aura_ui_terminal::animation::{AccentSpan, ACCENT_SWIPE};

    let mut stage = stage();
    stage.seed(false);
    stage.draw();
    let terminal = PaneTab::Chat(ChatTab::Terminal);
    let tab = stage.shell.chrome.spot(terminal).expect("the tab is drawn");
    stage.drag(tab, tab);
    assert_eq!(
        stage.chat().active,
        Some(terminal),
        "the label is lit at once"
    );
    assert_eq!(
        stage.chat().accent,
        Some(AccentSpan::on(0)),
        "the first frame starts on CHAT"
    );
    assert!(stage.shell.dirty(), "the swipe asks for the next frame");

    stage.now += Duration::from_millis(40);
    stage.draw();
    let midway = stage.chat().accent.expect("a tab shown");
    assert!(midway.start > 0.0 && midway.start < 1.0, "{midway:?}");
    assert!(stage.shell.dirty());

    stage.now += ACCENT_SWIPE;
    stage.draw();
    assert_eq!(stage.chat().accent, Some(AccentSpan::on(1)));
    assert!(!stage.shell.dirty(), "at rest, no more frames");
}

#[test]
fn a_file_dropped_on_the_window_attaches_to_the_message() {
    let dir = std::env::temp_dir().join(format!("aura-desktop-drop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("notes.md");
    std::fs::write(&path, "# notes").unwrap();
    let mut stage = stage();
    stage.draw();
    stage.shell.path_dropped(&path);
    let tui = &stage.shell.tabs.front_mut().tui;
    assert_eq!(tui.attached_count(), 1);
    assert_eq!(tui.input(), "[file 1] ");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_power_box_opens_the_power_menu_in_the_front_tab() {
    let mut stage = stage();
    assert!(stage.shell.tabs.front().tui.modal().is_none());
    stage.click(Hit::Power, MouseButton::Left);
    assert!(
        stage.shell.tabs.front().tui.modal().is_some(),
        "the menu is open"
    );
    assert!(
        stage.shell.take_effects().is_empty(),
        "the window stays open"
    );
}

#[test]
fn a_power_exit_in_any_tab_closes_the_window_once() {
    use aura_ui::events::{BuildCheck, PowerProgress, PowerStop, StopStage};
    let mut stage = stage();
    stage.shell.session_ended();
    assert!(stage.shell.take_effects().is_empty(), "no stop, no exit");

    let stopped = UiCommand::PowerProgress(PowerProgress {
        stop: PowerStop::Restart,
        stage: StopStage::Stopped {
            unfinished: 0,
            check: BuildCheck::Passed,
        },
    });
    stage.shell.tabs.apply(stopped);
    assert_eq!(stage.shell.take_effects(), [Effect::Exit]);
    assert_eq!(
        stage.shell.power_exit(),
        Some(aura_ui_terminal::PowerExit::Relaunch)
    );
    assert!(stage.shell.take_effects().is_empty(), "once");
}
