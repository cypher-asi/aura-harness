use super::*;
use aura_ui_terminal::components::menu::look::MIN_WIDTH;

#[test]
#[allow(clippy::cast_precision_loss)]
fn right_clicking_a_project_opens_its_menu() {
    let mut stage = stage();
    stage.seed(false);
    stage.draw();
    let text = stage.shell.text();
    let row = text
        .lines()
        .position(|line| line.contains("AGENT01"))
        .expect("the project is listed");
    let line = text.lines().nth(row).unwrap_or_default();
    let col = line
        .find("AGENT01")
        .map_or(0, |at| line[..at].chars().count());
    let cell = stage.shell.metrics.cell;
    let origin = stage
        .shell
        .metrics
        .origin(stage.shell.grid_area(), stage.shell.cols);
    let bar = tab_bar::height(&stage.shell.metrics);
    stage.shell.pointer_moved(Point::new(
        origin.x + (col as f32 + 0.5) * cell.width,
        origin.y + (row as f32 + 0.5) * cell.height + bar,
    ));
    stage.shell.button(MouseButton::Right, true, stage.now);
    stage.shell.button(MouseButton::Right, false, stage.now);
    stage.draw();
    let text = stage.shell.text();
    assert!(text.contains("Add agent"), "{text}");
    assert!(text.contains("Remove project"), "{text}");
    assert!(!text.contains("Remove project…"), "no label ends in …");
    // The painted card is as wide as the menu's cells: at least the
    // menu's least width and its frame.
    let (cell, area) = (stage.shell.metrics.cell, stage.shell.grid_area());
    let origin = stage.shell.metrics.origin(area, stage.shell.cols);
    let cards = (stage.shell.painter.overlay()).menu_cards(origin, cell, area.height);
    assert_eq!(cards.len(), 1, "one card painted");
    let [left, _, right, _] = cards[0].1;
    let least = (MIN_WIDTH + 2) as f32 * cell.width;
    assert!(right - left >= least - 1.0, "{} < {least}", right - left);
}

#[test]
fn copy_log_and_c_put_the_log_on_the_clipboard_and_say_so() {
    let mut stage = stage();
    stage.seed(false);
    stage.draw();
    let log = PaneTab::Chat(ChatTab::Log);
    let tab = stage.shell.chrome.spot(log).expect("the tab is drawn");
    stage.drag(tab, tab);
    let json = "{\"whole\":true}".to_string();
    stage.shell.commands([log_view(&json)]);
    stage.draw();
    let _ = stage.shell.take_effects();
    let on_button = copy_button(&stage);
    stage.drag(on_button, on_button);
    assert_eq!(stage.shell.take_effects(), [Effect::Copy(json.clone())]);
    stage.shell.copied(json.len(), Ok(()));
    stage.shell.tabs.front_mut().tui.settle_notification();
    stage.draw();
    let text = stage.shell.text();
    assert!(text.contains("Copied the log"), "{text}");
    assert!(text.contains("✓ Copied"), "{text}");

    stage.type_text("c");
    stage.draw();
    assert_eq!(stage.shell.take_effects(), [Effect::Copy(json)]);
}

/// Agent `a1`'s run log, one run, whose whole file is `json`.
fn log_view(json: &str) -> UiCommand {
    use aura_ui::events::{LogRunView, LogView};
    UiCommand::ForAgent {
        agent_id: "a1".into(),
        command: Box::new(UiCommand::LogView(Box::new(LogView {
            agent_id: "a1".into(),
            path: "/runs/r/log.json".into(),
            json: json.to_string(),
            runs: vec![LogRunView {
                run_id: "r".into(),
                title: "fix it".into(),
                ..LogRunView::default()
            }],
        }))),
    }
}

/// The window point on the run log's copy button.
fn copy_button(stage: &Stage) -> Point {
    let button = stage
        .shell
        .tabs
        .front()
        .tui
        .run_log()
        .copy_button_area()
        .expect("the button is drawn");
    let origin = stage
        .shell
        .metrics
        .origin(stage.shell.grid_area(), stage.shell.cols);
    let cell = stage.shell.metrics.cell;
    Point::new(
        origin.x + (f32::from(button.x) + 1.5) * cell.width,
        origin.y + (f32::from(button.y) + 0.5) * cell.height,
    )
}
