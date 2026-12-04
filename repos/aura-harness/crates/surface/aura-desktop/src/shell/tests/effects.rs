//! What the window asks of the desktop: attention and the file picker.

use super::*;

#[test]
fn a_bell_asks_for_attention() {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.frame(stage.now);
    assert!(stage.shell.take_effects().is_empty());
    let alerts = stage.shell.tabs.settings().alerts;
    if alerts.desktop {
        // Not from a test: it would pop up a notification.
        return;
    }
    stage.shell.commands([UiCommand::ForAgent {
        agent_id: "a1".into(),
        command: Box::new(UiCommand::RequestApproval {
            id: "r1".into(),
            tool: "run_command".into(),
            description: "rm -rf target/".into(),
            always: "`rm` commands in this project".into(),
        }),
    }]);
    let effects = stage.shell.take_effects();
    assert_eq!(
        effects.contains(&Effect::Attention),
        alerts.bell,
        "{effects:?}"
    );
}

#[test]
fn the_attach_button_opens_the_file_picker_and_picked_files_attach() {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.frame(stage.now);
    stage.shell.take_effects();
    let tab = stage.shell.tabs.front().id;
    stage.shell.tabs.front_mut().tui.request_attach();
    stage.shell.frame(stage.now);
    assert!(stage
        .shell
        .take_effects()
        .contains(&Effect::PickFiles { tab }));
    let dir = std::env::temp_dir().join(format!("aura-picker-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("notes.txt");
    std::fs::write(&file, "hello").unwrap();
    stage.shell.files_picked(tab, &[file]);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(stage.shell.tabs.front().tui.input().contains("[file 1]"));
}
