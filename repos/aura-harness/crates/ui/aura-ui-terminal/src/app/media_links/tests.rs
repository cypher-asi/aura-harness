use super::*;
use crate::events::UiCommand;
use tokio::sync::mpsc;

const LINK: &str = "aura-media:1764590000000-a1b2c3/my%20clip.mp4";

fn app() -> (App, mpsc::Receiver<UiEvent>) {
    let (tx, rx) = mpsc::channel(16);
    let mut app = App::new();
    app.link.event_tx = Some(tx);
    (app, rx)
}

/// An MP4 header the file view takes as a video.
fn clip(dir: &Path) -> PathBuf {
    let path = dir.join("clip.mp4");
    std::fs::write(&path, b"\0\0\0\x18ftypisom\0\0\x02\0isomiso2").unwrap();
    path
}

#[test]
fn a_click_fetches_the_media_then_shows_its_card() {
    let (mut app, mut rx) = app();
    app.follow_link(LINK);
    assert!(matches!(rx.try_recv(), Ok(UiEvent::FetchMedia(link)) if link == LINK));
    let Some(DetailView::File(view)) = app.detail_view() else {
        panic!("a file view");
    };
    assert_eq!(view.title, "my clip.mp4");
    assert!(view.is_fetching(LINK));

    let dir = tempfile::tempdir().unwrap();
    let path = clip(dir.path());
    app.process_command(UiCommand::MediaFetched(MediaFetched {
        link: LINK.to_string(),
        result: Ok(path.clone()),
    }));
    let Some(DetailView::File(view)) = app.detail_view() else {
        panic!("a file view");
    };
    assert_eq!(view.title, "my clip.mp4");
    assert_eq!(view.path, path);
    assert!(view.media().is_some(), "{:?}", view.body);
}

#[test]
fn a_failed_fetch_says_why() {
    let (mut app, _rx) = app();
    app.follow_link(LINK);
    app.process_command(UiCommand::MediaFetched(MediaFetched {
        link: LINK.to_string(),
        result: Err("sign in to zID".to_string()),
    }));
    let Some(DetailView::File(view)) = app.detail_view() else {
        panic!("a file view");
    };
    assert!(matches!(&view.body, FileBody::Note(note) if note.ends_with("sign in to zID")));
}

#[test]
fn an_answer_for_a_view_no_longer_open_is_dropped() {
    let (mut app, _rx) = app();
    app.follow_link(LINK);
    app.close_detail();
    let dir = tempfile::tempdir().unwrap();
    app.process_command(UiCommand::MediaFetched(MediaFetched {
        link: LINK.to_string(),
        result: Ok(clip(dir.path())),
    }));
    assert_eq!(app.detail_view(), None);
}
