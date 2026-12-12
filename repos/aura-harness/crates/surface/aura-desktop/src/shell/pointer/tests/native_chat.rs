use super::*;
use crate::chat::hits::ChatHit;
use aura_core_types::attachments::AttachmentKind;
use aura_ui::events::{AttachmentView, MessageData, MessageRole, UploadState};
use std::sync::Arc;

const REPLY: &str = "Read [the docs](https://example.com/docs) first.\n\n```sh\nls -la\n```";

/// A stage whose chat the window draws, with a message carrying an
/// image and a file and a reply with a link and code.
pub(super) fn native() -> Stage {
    let mut stage = unpainted();
    stage.draw();
    stage.draw();
    stage
}

/// The stage of [`native`] before any frame, so no thumbnail is asked
/// for yet.
fn unpainted() -> Stage {
    let mut stage = stage();
    stage.seed(false);
    let mut sent = MessageData::new(MessageRole::User, "see [image 1] and [file 1]");
    sent.attachments = vec![
        view(AttachmentKind::Image, "shot.png", Some(png())),
        view(AttachmentKind::File, "notes.txt", None),
    ];
    stage.shell.commands([
        UiCommand::ShowMessage(sent),
        UiCommand::ShowMessage(MessageData::new(MessageRole::Assistant, REPLY)),
    ]);
    stage
}

fn png() -> Arc<[u8]> {
    let image = image::RgbaImage::from_pixel(64, 48, image::Rgba([10, 200, 10, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    Arc::from(bytes.into_inner())
}

fn view(kind: AttachmentKind, name: &str, preview: Option<Arc<[u8]>>) -> AttachmentView {
    AttachmentView {
        upload_id: None,
        kind,
        name: name.to_string(),
        media_type: "image/png".to_string(),
        bytes: 120,
        label: 1,
        workspace_path: String::new(),
        local_path: None,
        preview,
        state: UploadState::Stored,
    }
}

/// Where `want` is under the pointer, as the window's pointer gets it.
pub(super) fn spot(stage: &Stage, want: impl Fn(&ChatHit) -> bool) -> Point {
    stage
        .shell
        .painter
        .chat()
        .find(want)
        .expect("painted somewhere")
}

pub(super) fn click(stage: &mut Stage, at: Point) {
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
}

#[test]
fn a_link_is_a_hand_and_the_words_round_it_are_text() {
    let mut stage = native();
    let link = spot(&stage, |hit| matches!(hit, ChatHit::Link { .. }));
    stage.shell.pointer_moved(link);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer);
    let text = spot(&stage, |hit| matches!(hit, ChatHit::Text { .. }));
    stage.shell.pointer_moved(text);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Text);
    assert!(
        !stage.shell.tabs.front().tui.hovers_link(),
        "the terminal UI hears nothing of the pointer over the chat"
    );
}

#[test]
fn the_copy_button_copies_the_code() {
    let mut stage = native();
    let copy = spot(&stage, |hit| matches!(hit, ChatHit::Copy { .. }));
    click(&mut stage, copy);
    stage.draw();
    assert_eq!(
        stage.shell.take_effects(),
        [Effect::Copy("ls -la".to_string())]
    );
    let Some(ChatHit::Copy { block, element }) = stage.shell.painter.chat().hit(copy) else {
        panic!("the copy button is still under the pointer");
    };
    let view = stage
        .shell
        .tabs
        .front()
        .tui
        .chat_view()
        .expect("handed over");
    assert_eq!(
        view.copied,
        Some((block, element)),
        "the button shows it copied at once, as the grid's copy buttons do"
    );
}

#[test]
fn a_sent_image_opens_in_the_viewer() {
    let mut stage = native();
    let image = spot(&stage, |hit| {
        matches!(hit, ChatHit::Attachment { index: 0, .. })
    });
    stage.shell.pointer_moved(image);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer);
    click(&mut stage, image);
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(
        tui.image_viewer_position(),
        Some((0, 1)),
        "the viewer modal"
    );
    assert!(tui.detail_view().is_none(), "not a panel view");
}

#[test]
fn a_file_without_a_copy_opens_nothing() {
    let mut stage = native();
    let file = spot(&stage, |hit| {
        matches!(hit, ChatHit::Attachment { index: 1, .. })
    });
    click(&mut stage, file);
    assert!(stage.shell.tabs.front().tui.detail_view().is_none());
    assert!(stage
        .shell
        .tabs
        .front()
        .tui
        .image_viewer_position()
        .is_none());
    assert!(stage.shell.take_effects().is_empty());
}

#[test]
fn a_group_of_steps_opens_and_closes_from_its_row() {
    let mut stage = native();
    let mut step = aura_ui_terminal::Message::activity(
        aura_ui_terminal::Activity::tool("c1", "read_file", "{\"path\":\"a.rs\"}"),
        false,
    );
    step.update_activity(|activity| activity.finish("read"));
    stage.shell.tabs.front_mut().tui.add_message(step);
    stage.draw();
    let rows = |stage: &Stage| {
        let view = stage.shell.tabs.front().tui.chat_view().unwrap();
        let block = view.doc.blocks.last().unwrap();
        (block.id, block.revision)
    };
    let before = rows(&stage);
    let toggle = spot(&stage, |hit| matches!(hit, ChatHit::RowToggle { .. }));
    click(&mut stage, toggle);
    stage.draw();
    let after = rows(&stage);
    assert_eq!(before.0, after.0);
    assert_ne!(before.1, after.1, "the step opened");
}

#[test]
fn a_sent_images_thumbnail_is_decoded_and_painted() {
    let mut stage = native();
    stage.land_thumbnails();
    stage.shell.dirty = true;
    let scene = stage.shell.frame(stage.now).clone();
    let images = scene
        .quads
        .iter()
        .filter(|quad| quad.fill == crate::scene::Fill::Image && quad.h > 30)
        .count();
    assert_eq!(images, 1, "the thumbnail, fitted to its box");
}

#[test]
fn a_url_in_a_warning_is_a_link_alone_or_after_another_notice() {
    const URL: &str = "https://example.com/limits";
    for before in [None, Some(UiCommand::ShowSuccess("saved".to_string()))] {
        let mut stage = stage();
        stage.seed(false);
        let warning = UiCommand::ShowWarning(format!("rate limited, see {URL}."));
        stage.shell.commands(before.into_iter().chain([warning]));
        stage.draw();
        stage.draw();
        let notices = (stage.shell.tabs.front().tui.chat_view())
            .and_then(|view| view.doc.blocks.last().cloned())
            .expect("the notices are drawn");
        let link = spot(
            &stage,
            |hit| matches!(hit, ChatHit::Link { block, .. } if *block == notices.id),
        );
        stage.shell.pointer_moved(link);
        assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer);
        let Some(ChatHit::Link { link, .. }) = stage.shell.painter.chat().hit(link) else {
            panic!("a link under the pointer");
        };
        assert_eq!(notices.links[link].as_ref(), URL, "the full stop left out");

        let words = spot(
            &stage,
            |hit| matches!(hit, ChatHit::Text { block, .. } if *block == notices.id),
        );
        stage.shell.pointer_moved(words);
        assert_eq!(stage.shell.cursor_icon(), CursorIcon::Text);
    }
}

/// Where the last block's top is drawn now and after a turn's third and
/// a whole turn, after a click on its toggle at `stage.now`.
fn fold_tops(stage: &mut Stage, id: u64) -> [f32; 3] {
    let top = |stage: &Stage| stage.shell.painter.chat().top_of(id).expect("on screen");
    let toggle = spot(
        stage,
        |hit| matches!(hit, ChatHit::RowToggle { block, row: 0 } if *block == id),
    );
    click(stage, toggle);
    stage.draw();
    let start = top(stage);
    assert!(stage.shell.dirty, "frames keep coming while it folds");
    // `dirty` holds while the click's request waits; this, only once the
    // frame took it and started the fold.
    assert!(stage.shell.painter.chat().folding(stage.now), "under way");
    stage.now += aura_ui::design::FOLD / 3;
    stage.draw();
    let middle = top(stage);
    stage.now += aura_ui::design::FOLD;
    stage.draw();
    assert!(!stage.shell.painter.chat().folding(stage.now), "done");
    [start, middle, top(stage)]
}

/// Two finished steps under the chat, as one group; its block's id and
/// top as drawn.
fn add_steps(stage: &mut Stage) -> (u64, f32) {
    for (call, path) in [("c1", "a.rs"), ("c2", "b.rs")] {
        let input = format!("{{\"path\":\"{path}\"}}");
        let tool = aura_ui_terminal::Activity::tool(call, "read_file", &input);
        let mut step = aura_ui_terminal::Message::activity(tool, false);
        step.update_activity(|activity| activity.finish("read"));
        stage.shell.tabs.front_mut().tui.add_message(step);
    }
    stage.draw();
    let id = (stage.shell.tabs.front().tui.chat_view())
        .and_then(|view| Some(view.doc.blocks.last()?.id))
        .unwrap();
    (id, stage.shell.painter.chat().top_of(id).unwrap())
}

#[test]
fn a_group_of_steps_folds_open_and_shut_over_the_turn() {
    let mut stage = native();
    // A reply longer than the chat, so it follows the end.
    let long: Vec<String> = (0..60).map(|i| format!("line {i}")).collect();
    let reply = MessageData::new(MessageRole::Assistant, long.join("\n\n"));
    stage.shell.commands([UiCommand::ShowMessage(reply)]);
    let (id, closed) = add_steps(&mut stage);

    // Sitting on the end, the group grows upward as it opens.
    let [start, middle, open] = fold_tops(&mut stage, id);
    assert!((start - closed).abs() < 0.5, "{start} from {closed}");
    assert!(open < middle && middle < start, "{start} {middle} {open}");
    stage.shell.dirty = true;
    stage.draw();
    let still = stage.shell.painter.chat().top_of(id).unwrap();
    assert!((still - open).abs() < 0.5, "lands where it is drawn after");

    let [start, middle, shut] = fold_tops(&mut stage, id);
    assert!((start - open).abs() < 0.5, "{start} from {open}");
    assert!(start < middle && middle < shut, "{start} {middle} {shut}");
    assert!((shut - closed).abs() < 0.5, "{shut} back at {closed}");
}

#[test]
fn under_a_short_exchange_a_group_of_steps_opens_downward() {
    let mut stage = native();
    let (id, closed) = add_steps(&mut stage);
    // The sent message heads the view, so the group's top holds still.
    for top in fold_tops(&mut stage, id) {
        assert!((top - closed).abs() < 0.5, "{top} from {closed}");
    }
}

/// A thumbnail decoded on the frame of the click: the painter drops the
/// blocks painted with its placeholder, and the group must still fold
/// from the rows it had before.
#[test]
fn a_thumbnail_landing_with_the_click_leaves_the_fold_running() {
    let mut stage = unpainted();
    // The first frame asks for the image; no frame takes it until the
    // click's.
    let (id, closed) = add_steps(&mut stage);
    assert!(
        stage.shell.painter.chat().waiting(),
        "the image is asked for"
    );
    stage.shell.painter.chat_mut().wait_for_thumbnails();

    for top in fold_tops(&mut stage, id) {
        assert!((top - closed).abs() < 0.5, "{top} from {closed}");
    }
    assert!(!stage.shell.painter.chat().waiting(), "it landed");
}

/// A click on a step's row inside an open group, as the window gets it,
/// opens that step and leaves the group open; it switches at once, as
/// the fold motion runs from a block's first row.
#[test]
fn a_click_on_a_step_inside_an_open_group_opens_that_step() {
    let mut stage = native();
    let (id, _) = add_steps(&mut stage);
    let header = spot(
        &stage,
        |hit| matches!(hit, ChatHit::RowToggle { block, row: 0 } if *block == id),
    );
    click(&mut stage, header);
    stage.draw();
    assert!(
        stage.shell.painter.chat().folding(stage.now),
        "the group folds open"
    );
    stage.pass(aura_ui::design::FOLD * 2);
    stage.draw();
    let tall = |stage: &Stage| {
        let chat = stage.shell.painter.chat();
        chat.bottom_of(id).unwrap() - chat.top_of(id).unwrap()
    };
    let open = tall(&stage);
    let step = spot(
        &stage,
        |hit| matches!(hit, ChatHit::RowToggle { block, row: 1 } if *block == id),
    );
    click(&mut stage, step);
    stage.draw();
    assert!(!stage.shell.painter.chat().folding(stage.now), "at once");
    assert!(tall(&stage) > open, "the first read opened in place");
}
