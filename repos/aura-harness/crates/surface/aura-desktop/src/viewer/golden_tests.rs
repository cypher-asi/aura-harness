//! The lightbox's look, pinned in pixel goldens (`crate::golden`): half
//! open, open with its picture, loading, failed, and holding the picture
//! before through a step. The worker is answered by hand, on a fixed
//! clock.

use super::lightbox::LOADING_DELAY;
use super::worker::{Answer, Request};
use super::*;
use crate::geom::{rgba, Size};
use crate::golden::{check_layers, Page};
use crate::grid::{Metrics, Palette};
use crate::scene::{Layers, Picture};
use aura_ui::design::FOLD;
use aura_ui_terminal::view::chat::{GalleryImage, ImageSource};
use ratatui::layout::Rect;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

const WINDOW: Size = Size::new(800.0, 600.0);

fn image(id: u64) -> HostedImage {
    HostedImage {
        body: Rect::new(0, 0, 100, 40),
        image: GalleryImage {
            id,
            name: format!("shot-{id}.png"),
            media_type: "image/png".to_string(),
            bytes: 2048,
            source: ImageSource::default(),
        },
        position: (0, 3),
    }
}

/// A picture of image `id`: bands of colour, so a shift shows.
#[allow(clippy::cast_possible_truncation)]
fn picture(id: u64) -> Arc<Picture> {
    let (width, height) = (160_u32, 90_u32);
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let band = ((x / 20 + y / 15) % 3) as u8;
            rgba.extend_from_slice(&[40 + band * 70, 200 - band * 60, (id as u8) * 60, 255]);
        }
    }
    Arc::new(Picture {
        id,
        width,
        height,
        rgba: Arc::from(rgba),
    })
}

struct Bench {
    viewer: ImageViewer,
    lightbox: Lightbox,
    _requests: Receiver<Request>,
    answers: Sender<Answer>,
    start: Instant,
}

impl Bench {
    fn new() -> Self {
        let (ask, requests) = mpsc::channel();
        let (answers, answered) = mpsc::channel();
        Self {
            viewer: ImageViewer::with_worker(ask, answered),
            lightbox: Lightbox::default(),
            _requests: requests,
            answers,
            start: Instant::now(),
        }
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn answer(&self, id: u64, read: bool) {
        let room = room(WINDOW, Metrics::new(14.0));
        let size = (room.width as u32, room.height as u32);
        let picture = read.then(|| picture(id));
        let _ = self.answers.send(Answer { id, size, picture });
    }

    /// The frame `at` after the start showing image `id`, checked
    /// against golden `name` when given.
    fn frame(&mut self, id: u64, at: Duration, name: Option<&str>) {
        self.lightbox.show(Some(image(id)), self.start + at);
        let palette = Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber"));
        crate::text::with(|text| {
            let frame = Frame {
                text: &mut *text,
                metrics: Metrics::new(14.0),
                palette,
                window: WINDOW,
            };
            let mut out = Layers::default();
            let drawn = (self.viewer).paint_lightbox(&mut self.lightbox, frame, &mut out);
            if let Some(name) = name {
                let page = Page {
                    width: 800,
                    height: 600,
                    background: rgba(palette.bg),
                };
                check_layers(name, page, &out, drawn, text);
            }
        });
    }
}

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

#[test]
fn the_lightbox_half_open_and_open_looks_as_ever() {
    let mut bench = Bench::new();
    bench.frame(1, Duration::ZERO, None);
    bench.answer(1, true);
    bench.frame(1, FOLD / 2, Some("lightbox-half-open"));
    bench.frame(1, FOLD + ms(10), Some("lightbox-open"));
}

#[test]
fn the_lightbox_loading_failed_and_holding_looks_as_ever() {
    let mut bench = Bench::new();
    bench.frame(1, Duration::ZERO, None);
    bench.frame(1, LOADING_DELAY, Some("lightbox-loading"));
    bench.answer(1, true);
    bench.frame(1, ms(1000), None);
    bench.frame(2, ms(2000), Some("lightbox-holding"));
    bench.answer(2, false);
    bench.frame(2, ms(2010), Some("lightbox-failed"));
}
