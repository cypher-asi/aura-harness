//! Stepping through the gallery: the picture before stays until the next
//! comes, the loading icon only past the delay, a failure at once. The
//! worker is answered by hand, on a fixed clock.

use super::lightbox::LOADING_DELAY;
use super::worker::{Answer, Request};
use super::*;
use crate::geom::Size;
use crate::grid::{Metrics, Palette};
use crate::scene::Layers;
use crate::text::TextSystem;
use aura_ui_terminal::view::chat::{GalleryImage, ImageSource};
use ratatui::layout::Rect;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

const WINDOW: Size = Size::new(800.0, 600.0);

/// Image `id` of the gallery, never read: the worker is the test.
fn image(id: u64) -> HostedImage {
    HostedImage {
        body: Rect::new(0, 0, 100, 40),
        image: GalleryImage {
            id,
            name: format!("shot-{id}.png"),
            media_type: "image/png".to_string(),
            bytes: 1,
            source: ImageSource::default(),
        },
        position: (0, 3),
    }
}

/// What a frame drew: the picture it draws from, and its quads.
struct Painted {
    picture: Option<Arc<Picture>>,
    out: Layers,
}

impl Painted {
    /// The id of the picture drawn: the image's id, as answered.
    fn picture_id(&self) -> Option<u64> {
        self.picture.as_ref().map(|picture| picture.id)
    }

    /// Whether a picture quad is drawn.
    fn has_picture_quad(&self) -> bool {
        let quads = self.out.under.iter().chain(&self.out.over);
        quads.into_iter().any(|quad| quad.fill == Fill::Picture)
    }

    /// Whether the image icon (and its caption) is drawn instead.
    fn shows_icon(&self) -> bool {
        !self.out.over.is_empty() && !self.has_picture_quad()
    }
}

/// A lightbox, its viewer and the worker's other end.
struct Bench {
    viewer: ImageViewer,
    lightbox: Lightbox,
    requests: Receiver<Request>,
    answers: Sender<Answer>,
    text: TextSystem,
    start: Instant,
}

impl Bench {
    fn new() -> Self {
        let (ask, requests) = mpsc::channel();
        let (answers, answered) = mpsc::channel();
        Self {
            viewer: ImageViewer::with_worker(ask, answered),
            lightbox: Lightbox::default(),
            requests,
            answers,
            text: TextSystem::new(),
            start: Instant::now(),
        }
    }

    /// The frame `at` after the start, showing image `id`.
    fn frame(&mut self, id: u64, at: Duration) -> Painted {
        self.lightbox.show(Some(image(id)), self.start + at);
        let theme = aura_ui_terminal::Theme::by_name("cyber");
        let frame = Frame {
            text: &mut self.text,
            metrics: Metrics::new(14.0),
            palette: Palette::from_theme(&theme),
            window: WINDOW,
        };
        let mut out = Layers::default();
        let picture = self
            .viewer
            .paint_lightbox(&mut self.lightbox, frame, &mut out);
        Painted { picture, out }
    }

    /// The size the lightbox asks pictures at.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn size() -> (u32, u32) {
        let room = room(WINDOW, Metrics::new(14.0));
        (room.width as u32, room.height as u32)
    }

    /// The worker answers image `id`: its picture, whose id is the
    /// image's, or that it can't be read.
    fn answer(&self, id: u64, read: bool) {
        let picture = read.then(|| {
            Arc::new(Picture {
                id,
                width: 40,
                height: 20,
                rgba: Arc::from(vec![0; 40 * 20 * 4]),
            })
        });
        let size = Self::size();
        self.answers.send(Answer { id, size, picture }).unwrap();
    }

    /// How many requests the worker got since last asked.
    fn requests(&self) -> usize {
        self.requests.try_iter().count()
    }

    /// Image 1 opened and its picture painted, by 10 ms.
    fn showing_first() -> Self {
        let mut bench = Self::new();
        bench.frame(1, Duration::ZERO);
        bench.answer(1, true);
        assert_eq!(bench.frame(1, ms(10)).picture_id(), Some(1));
        bench
    }
}

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

#[test]
fn a_step_keeps_the_picture_before_until_the_next_one_comes() {
    let mut bench = Bench::showing_first();
    let step = ms(1000);
    let waiting = bench.frame(2, step);
    assert_eq!(waiting.picture_id(), Some(1), "the picture before stays");
    assert!(waiting.has_picture_quad(), "drawn, no icon in its place");
    assert!(
        bench.lightbox.drawn().is_some(),
        "a press on it keeps it open"
    );
    bench.answer(2, true);
    let landed = bench.frame(2, step + ms(30));
    assert_eq!(landed.picture_id(), Some(2));
    assert!(landed.has_picture_quad());
}

#[test]
fn a_slow_picture_shows_the_loading_icon_only_past_the_delay() {
    let mut bench = Bench::showing_first();
    let step = ms(1000);
    bench.frame(2, step);
    let before = bench.frame(2, step + LOADING_DELAY - ms(1));
    assert_eq!(before.picture_id(), Some(1), "still the picture before");
    let past = bench.frame(2, step + LOADING_DELAY);
    assert_eq!(past.picture_id(), None);
    assert!(past.shows_icon(), "the loading icon");
    assert!(bench.lightbox.drawn().is_none());
    bench.answer(2, true);
    assert_eq!(bench.frame(2, step + ms(500)).picture_id(), Some(2));
}

#[test]
fn quick_steps_land_on_the_last_image_never_one_stepped_past() {
    let mut bench = Bench::showing_first();
    let step = ms(1000);
    bench.frame(2, step);
    bench.frame(3, step + ms(20));
    bench.answer(2, true);
    let between = bench.frame(3, step + ms(40));
    assert_eq!(between.picture_id(), Some(1), "not the one stepped past");
    assert!(!between.shows_icon());
    bench.answer(3, true);
    assert_eq!(bench.frame(3, step + ms(60)).picture_id(), Some(3));
}

#[test]
fn an_image_that_cannot_be_read_shows_the_error_at_once() {
    let mut bench = Bench::showing_first();
    let step = ms(1000);
    bench.frame(2, step);
    bench.answer(2, false);
    let failed = bench.frame(2, step + ms(10));
    assert_eq!(failed.picture_id(), None, "not the picture before");
    assert!(failed.shows_icon(), "the faint icon, inside the delay");
    assert!(bench.lightbox.drawn().is_none());
}

#[test]
fn a_first_opening_shows_only_the_backdrop_until_the_delay() {
    let mut bench = Bench::new();
    bench.frame(1, Duration::ZERO);
    let opening = bench.frame(1, ms(50));
    assert!(!opening.out.under.is_empty(), "the backdrop, fading in");
    assert!(opening.out.over.is_empty(), "no icon, no caption");
    let later = bench.frame(1, LOADING_DELAY - ms(1));
    assert!(later.out.over.is_empty());
    let slow = bench.frame(1, LOADING_DELAY);
    assert!(slow.shows_icon(), "slow: the icon");
}

#[test]
fn a_step_back_to_an_image_just_seen_shows_it_at_once() {
    let mut bench = Bench::showing_first();
    bench.frame(2, ms(1000));
    bench.answer(2, true);
    assert_eq!(bench.frame(2, ms(1010)).picture_id(), Some(2));
    bench.requests();
    let back = bench.frame(1, ms(1020));
    assert_eq!(back.picture_id(), Some(1), "kept: no wait");
    assert_eq!(bench.requests(), 0, "nothing asked of the worker");
}

#[test]
fn a_reopening_never_shows_a_picture_of_the_last_opening() {
    let mut bench = Bench::showing_first();
    bench.lightbox.show(None, bench.start + ms(100));
    bench.lightbox.show(None, bench.start + ms(2000));
    let reopened = bench.frame(2, ms(3000));
    assert_eq!(reopened.picture_id(), None);
    assert!(reopened.out.over.is_empty(), "the backdrop alone");
}
