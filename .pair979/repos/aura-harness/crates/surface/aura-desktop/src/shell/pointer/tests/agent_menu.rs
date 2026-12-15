//! The agent menu in the desktop app: a right click on a member's row in
//! MEMBERS, on a member's avatar in the chat the window draws, or on the
//! bar over a member's chat opens that member's menu, and its items send
//! what they name for it.

use super::queue_menu::click_over_lists;
use super::support::{cell_of, cell_point};
use super::*;
use crate::chat::hits::{ChatHit, SpotKind};
use aura_ui::events::{
    AgentSummary, ChannelCommand, ChannelPostAuthor, ChannelPostView, ChannelSummary,
};
use aura_ui_terminal::{AgentsTab, SidePanelTab};

/// `#zode` open on its coordinator `a1`'s chat, its MEMBERS showing,
/// with the member `RE37` (`re37`) and a post of it in the chat.
fn channel() -> Stage {
    let member = |id: &str, code: &str| AgentSummary {
        id: id.into(),
        name: format!("rust-engineer {code}"),
        code: Some(code.into()),
        ..AgentSummary::default()
    };
    let mut stage = stage();
    stage.seed(false);
    let now = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap();
    let post = ChannelPostView {
        seq: 1,
        author: ChannelPostAuthor::Agent {
            id: "re37".into(),
            code: Some("RE37".into()),
            name: "rust-engineer RE37".into(),
        },
        text: "the parser is fixed".into(),
        at_ms: now + 1000,
        ..ChannelPostView::default()
    };
    stage
        .shell
        .commands([UiCommand::SetChannels(vec![ChannelSummary {
            id: "c1".into(),
            slug: "zode".into(),
            coordinator_id: "a1".into(),
            members: vec![member("a1", "CO1"), member("re37", "RE37")],
            ..ChannelSummary::default()
        }])]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    tui.open_channel_by_id("c1");
    tui.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelMembers));
    stage
        .shell
        .commands([UiCommand::Channel(ChannelCommand::SetPosts {
            channel_id: "c1".into(),
            posts: vec![post],
        })]);
    stage.draw();
    stage.draw();
    stage
}

fn right_press(stage: &mut Stage, at: Point) {
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Right, true, stage.now);
    stage.shell.button(MouseButton::Right, false, stage.now);
    stage.draw();
}

/// The cell of `needle` in the right column, past the chat.
fn in_members(stage: &Stage, needle: &str) -> Position {
    let half = stage.shell.cols / 2;
    (0..stage.shell.rows)
        .find_map(|row| {
            let text: String = (stage.shell.shown_row(row).iter())
                .map(|cell| cell.symbol())
                .collect();
            let at = text.rfind(needle)?;
            let col = u16::try_from(text[..at].chars().count()).ok()?;
            (col > half).then_some(Position::new(col, row))
        })
        .unwrap_or_else(|| panic!("{needle} in MEMBERS:\n{}", stage.shell.text()))
}

fn menu_areas(stage: &Stage) -> String {
    let tui = &stage.shell.tabs.front().tui;
    format!("{:?}", tui.context_menu_areas())
}

#[test]
fn a_members_row_opens_its_menu_and_archive_asks_before_it_sends() {
    let mut stage = channel();
    let row = in_members(&stage, "RE37");
    let at = cell_point(&stage, row.x, row.y);
    right_press(&mut stage, at);
    let text = stage.shell.text();
    for item in ["Open chat", "Archive"] {
        assert!(text.contains(item), "{item}:\n{text}");
    }
    assert!(!text.contains("Archive…"), "{text}");
    let _ = stage.asked();
    let archive = cell_of(&stage, "Archive").expect("the item is drawn");
    click_over_lists(&mut stage, archive);
    assert!(
        !stage.asked().iter().any(|e| e.contains("ArchiveAgent")),
        "not before y"
    );
    stage.type_text("y");
    stage.draw();
    let asked = stage.asked();
    assert!(
        asked.iter().any(|e| e.contains("ArchiveAgent(\"re37\")")),
        "{asked:?}"
    );
}

#[test]
fn a_members_name_and_avatar_in_the_chat_open_its_menu() {
    let stage_points = |stage: &Stage| {
        let chat = stage.shell.painter.chat();
        let name = chat
            .find(|hit| matches!(hit, ChatHit::Link { .. }))
            .expect("the member's name links");
        let avatar_x = (chat.painted_spots().iter())
            .flat_map(|(_, spots)| spots.iter())
            .find(|spot| matches!(spot.kind, SpotKind::Avatar { .. }))
            .map(|spot| (spot.rect[0] + spot.rect[2]) / 2.0)
            .expect("an avatar that links");
        [name, Point::new(avatar_x, name.y)]
    };
    for at in stage_points(&channel()) {
        let mut stage = channel();
        assert!(menu_areas(&stage).contains("[]"), "no menu yet");
        right_press(&mut stage, at);
        let text = stage.shell.text();
        assert!(
            text.contains("Open chat"),
            "the agent menu at {at:?}:\n{text}"
        );
        assert!(!text.contains(" Copy "), "not the text menu:\n{text}");
    }
}

#[test]
fn the_bar_over_a_members_chat_opens_its_menu() {
    let mut stage = channel();
    stage
        .shell
        .commands([UiCommand::SetActiveAgent("re37".into())]);
    stage.draw();
    let tab = (stage.shell.chrome)
        .spot(PaneTab::Chat(ChatTab::Chat))
        .expect("the chat's tab is drawn");
    let bar = tab_bar::height(&stage.shell.metrics);
    right_press(&mut stage, Point::new(tab.x, tab.y + bar));
    let text = stage.shell.text();
    assert!(text.contains("Archive"), "the member's menu:\n{text}");
    assert!(
        !text.contains("Open chat"),
        "its chat is on screen:\n{text}"
    );
}
