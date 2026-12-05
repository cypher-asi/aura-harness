//! A click on an image in a message opens it full screen, in the
//! channel's chat and in a member's chat alike: the app dimmed under the
//! lightbox, the image fitted to the window. Esc and a press off the
//! image close it, fading out; a press on it keeps it open. The click
//! starts no selection and does nothing else of the message's, and while
//! the lightbox is up nothing under it answers the pointer.

use super::native_chat::{click, native, spot};
use super::support::click_on;
use super::*;
use crate::chat::hits::ChatHit;
use aura_core_types::attachments::AttachmentKind;
use aura_ui::design::FOLD;
use aura_ui::events::{
    AgentSummary, AttachmentView, ChannelCommand, ChannelPostAuthor, ChannelPostView,
    ChannelSummary, MessageData, MessageRole, UploadState,
};
use aura_ui_terminal::AgentsTab;
use std::sync::Arc;

fn png(width: u32, height: u32) -> Arc<[u8]> {
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([30, 60, 200, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    Arc::from(bytes.into_inner())
}

/// The user's message with a `width` × `height` image under its text.
fn with_image(width: u32, height: u32) -> MessageData {
    let mut sent = MessageData::new(MessageRole::User, "look at this [image 1]");
    sent.attachments = vec![AttachmentView {
        upload_id: None,
        kind: AttachmentKind::Image,
        name: "screen.png".to_string(),
        media_type: "image/png".to_string(),
        bytes: 1,
        label: 1,
        workspace_path: String::new(),
        local_path: None,
        preview: Some(png(width, height)),
        state: UploadState::Stored,
    }];
    sent
}

/// `#zode` open, coordinated by the seeded `a1`, with the member `re37`,
/// a post of the channel's in its chat and the user's message with an
/// image.
fn channel_chat() -> Stage {
    let member = |id: &str, code: &str| AgentSummary {
        id: id.into(),
        name: format!("rust-engineer {code}"),
        code: Some(code.into()),
        ..AgentSummary::default()
    };
    let mut stage = stage();
    stage.seed(false);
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
    stage.draw();
    click_on(&mut stage, "zode");
    let post = ChannelPostView {
        seq: 1,
        author: ChannelPostAuthor::User,
        text: "Morning, team".into(),
        at_ms: 1,
        ..ChannelPostView::default()
    };
    stage.shell.commands([
        UiCommand::Channel(ChannelCommand::SetPosts {
            channel_id: "c1".into(),
            posts: vec![post],
        }),
        UiCommand::ShowMessage(with_image(1600, 900)),
    ]);
    stage.draw();
    stage.draw();
    stage
}

/// [`channel_chat`] with the member `re37`'s own chat on screen, its
/// message carrying the image.
fn member_chat() -> Stage {
    let mut stage = channel_chat();
    stage.shell.commands([
        UiCommand::SetActiveAgent("re37".into()),
        UiCommand::ShowMessage(with_image(900, 1600)),
    ]);
    stage.draw();
    stage.draw();
    stage
}

/// Whether the chat on screen has a channel post among its blocks.
fn shows_posts(stage: &Stage) -> bool {
    let view = stage.shell.tabs.front().tui.chat_view().expect("a chat");
    view.doc
        .blocks
        .iter()
        .any(|block| block.id & (1 << 63) != 0)
}

fn image_spot(stage: &Stage) -> Point {
    spot(stage, |hit| {
        matches!(hit, ChatHit::Attachment { index: 0, .. })
    })
}

fn viewer_open(stage: &Stage) -> bool {
    stage
        .shell
        .tabs
        .front()
        .tui
        .image_viewer_position()
        .is_some()
}

/// The frame at the stage's clock once the lightbox's picture is made.
fn settled(stage: &mut Stage) -> crate::scene::Scene {
    stage.shell.dirty = true;
    stage.shell.frame(stage.now);
    stage.shell.painter.wait_for_picture();
    stage.shell.dirty = true;
    stage.shell.frame(stage.now).clone()
}

/// The frame `FOLD` on, the opening or closing the frame now starts
/// over.
fn after_the_fade(stage: &mut Stage) -> crate::scene::Scene {
    stage.shell.dirty = true;
    stage.shell.frame(stage.now);
    stage.now += FOLD + Duration::from_millis(1);
    settled(stage)
}

/// Check `scene` shows the lightbox: the window dimmed under one
/// picture, and return where the picture went, in the window.
fn lightbox_in(stage: &Stage, scene: &crate::scene::Scene) -> crate::geom::Rectangle {
    let window = stage.shell.window;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let whole = (0, 0, window.width as u32, window.height as u32);
    let dims = (scene.quads.iter())
        .filter(|quad| (quad.x, quad.y, quad.w, quad.h) == whole && quad.color == [0, 0, 0, 184]);
    assert_eq!(dims.count(), 1, "the app dimmed under it");
    let pictures: Vec<_> = (scene.quads.iter())
        .filter(|quad| quad.fill == crate::scene::Fill::Picture)
        .collect();
    assert_eq!(pictures.len(), 1, "one picture");
    let picture = scene.picture.as_ref().expect("the picture");
    let room = crate::viewer::room(window, stage.shell.metrics);
    let fitted = crate::viewer::fit((picture.width, picture.height), room);
    let quad = pictures[0];
    #[allow(clippy::cast_precision_loss)]
    let drawn = (quad.x as f32, quad.y as f32, quad.w as f32, quad.h as f32);
    assert_eq!(drawn, (fitted.x, fitted.y, fitted.width, fitted.height));
    fitted
}

#[test]
fn an_image_in_the_channels_chat_opens_full_screen_and_esc_closes_it() {
    let mut stage = channel_chat();
    assert!(shows_posts(&stage), "the channel's chat");
    let image = image_spot(&stage);
    stage.shell.pointer_moved(image);
    assert_eq!(
        stage.shell.cursor_icon(),
        CursorIcon::Pointer,
        "a hand on it"
    );
    click(&mut stage, image);
    assert!(viewer_open(&stage));

    let scene = after_the_fade(&mut stage);
    let shown = lightbox_in(&stage, &scene);
    let window = stage.shell.window;
    let room = crate::viewer::room(window, stage.shell.metrics);
    assert!(
        (shown.width - room.width).abs() <= 1.0 || (shown.height - room.height).abs() <= 1.0,
        "as large as the window allows: {shown:?} in {room:?}"
    );
    assert!(
        (shown.width / shown.height - 16.0 / 9.0).abs() < 0.02,
        "its shape kept"
    );
    assert_eq!(
        stage.shell.cursor_icon(),
        CursorIcon::Default,
        "nothing under it answers"
    );

    stage.key(ModifiersState::empty(), Press::of(NamedKey::Escape));
    assert!(!viewer_open(&stage), "Esc closes it");
    stage.shell.dirty = true;
    let fading = stage.shell.frame(stage.now).clone();
    assert!(fading.picture.is_some(), "it fades out rather than vanish");
    assert!(stage.shell.painter.lightbox_moving(stage.now));
    let gone = after_the_fade(&mut stage);
    assert!(gone.picture.is_none(), "gone once faded");
}

#[test]
fn an_image_in_a_members_chat_opens_and_a_press_off_it_closes_it() {
    let mut stage = member_chat();
    assert_eq!(stage.shell.tabs.front().tui.active_agent_id(), "re37");
    assert!(!shows_posts(&stage), "the member's own chat");
    let image = image_spot(&stage);
    click(&mut stage, image);
    assert!(viewer_open(&stage));
    let scene = after_the_fade(&mut stage);
    let shown = lightbox_in(&stage, &scene);
    assert!(
        (shown.height / shown.width - 16.0 / 9.0).abs() < 0.02,
        "tall, kept"
    );

    let middle = Point::new(shown.center_x(), shown.center_y());
    click(&mut stage, middle);
    assert!(viewer_open(&stage), "a press on the image keeps it open");
    let off = Point::new(4.0, stage.shell.window.height - 4.0);
    click(&mut stage, off);
    assert!(!viewer_open(&stage), "a press off it closes it");
    assert!(
        stage.shell.take_effects().is_empty(),
        "nothing under it was pressed"
    );
}

#[test]
fn a_click_on_a_thumbnail_selects_nothing_and_does_nothing_else() {
    let mut stage = native();
    let image = image_spot(&stage);
    stage.shell.pointer_moved(image);
    assert_eq!(
        stage.shell.chat_image_hover().map(|(_, at)| at),
        Some(0),
        "lit"
    );
    stage.asked();
    click(&mut stage, image);
    assert!(viewer_open(&stage));
    assert!(stage.shell.chat_selection().is_none(), "no text selected");
    assert!(
        stage.shell.take_effects().is_empty(),
        "nothing copied or opened"
    );
    let asked = stage.asked();
    assert!(
        asked.iter().all(|event| !event.contains("Open")),
        "no link or file opened: {asked:?}"
    );
    let tui = &stage.shell.tabs.front().tui;
    assert!(tui.detail_view().is_none(), "no panel over the chat");
}

#[test]
fn the_wheel_over_the_lightbox_leaves_the_chat_where_it_is() {
    let mut stage = channel_chat();
    let image = image_spot(&stage);
    click(&mut stage, image);
    after_the_fade(&mut stage);
    let before = stage
        .shell
        .tabs
        .front()
        .tui
        .chat_view()
        .map(|view| view.anchor);
    stage
        .shell
        .wheel(MouseScrollDelta::LineDelta(0.0, 3.0), stage.now);
    stage.draw();
    let after = stage
        .shell
        .tabs
        .front()
        .tui
        .chat_view()
        .map(|view| view.anchor);
    assert_eq!(before, after);
    assert!(viewer_open(&stage));
}
