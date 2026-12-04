//! The thumbnails, by desktop: their pixels, kept on the CPU, and where
//! each is in the atlas.
//!
//! A thumbnail gets a slot of the atlas once and is written over in
//! place when it changes ([`Atlas::rewrite`]), so a desktop that keeps
//! changing reuses the same rows instead of filling the atlas. When the
//! atlas starts over every thumbnail is stored again from its pixels.

use super::thumb::{Crop, Shrinker};
use super::FRONT_EVERY;
use crate::scene::{Fill, Motion, Quad, Scene};
use crate::text::{self, Atlas, Slot};
use std::time::{Duration, Instant};

/// One desktop's thumbnail.
struct Thumb {
    /// The tab's id
    id: u64,
    size: (u32, u32),
    /// Opaque RGBA rows
    rgba: Vec<u8>,
    /// Where it is in the atlas, and the atlas's generation then
    slot: Option<(Slot, u64)>,
    /// Whether `rgba` changed since it was put in the atlas
    written: bool,
    /// When it was last made
    made: Instant,
}

impl Thumb {
    /// Put the pixels in the atlas, of `generation`, unless they are there.
    fn store(&mut self, atlas: &mut Atlas, generation: u64) {
        let (width, height) = self.size;
        let kept = self
            .slot
            .filter(|(slot, made)| *made == generation && (slot.w, slot.h) == self.size);
        let rewritten = match kept {
            Some((slot, _)) => !self.written || atlas.rewrite(&slot, &self.rgba),
            None => false,
        };
        if !rewritten {
            self.slot = atlas
                .image(width, height, &self.rgba)
                .map(|slot| (slot, atlas.generation()));
        }
        self.written = false;
    }
}

/// Every desktop's thumbnail, and what the front one was made from.
#[derive(Default)]
pub struct Thumbs {
    kept: Vec<Thumb>,
    shrinker: Shrinker,
    /// The desktop the front thumbnail was last shrunk for, and when
    front: Option<(u64, Instant)>,
    /// The desktop in front was painted since
    stale: bool,
    /// A size whose thumbnails didn't fit in the atlas together: they are
    /// not stored again, and show as placeholders
    refused: Option<(u32, u32)>,
    pixels: Vec<u8>,
}

impl Thumbs {
    /// Drop the thumbnails of desktops not in `ids`.
    pub fn retain(&mut self, ids: &[u64]) {
        self.kept.retain(|thumb| ids.contains(&thumb.id));
    }

    /// Whether desktop `id` has a thumbnail `size` big.
    pub fn fits(&self, id: u64, size: (u32, u32)) -> bool {
        self.get(id).is_some_and(|thumb| thumb.size == size)
    }

    /// How long ago desktop `id`'s thumbnail was made; forever if never.
    pub fn shot_since(&self, id: u64, now: Instant) -> Duration {
        self.get(id).map_or(Duration::MAX, |thumb| {
            now.saturating_duration_since(thumb.made)
        })
    }

    /// The desktop in front was painted since its thumbnail was made.
    pub const fn mark_front_stale(&mut self) {
        self.stale = true;
    }

    pub const fn front_stale(&self) -> bool {
        self.stale
    }

    /// Whether the front desktop `id`'s thumbnail is to be shrunk again
    /// now: it has none this `size`, another desktop came in front, or
    /// it was painted since and the last was [`FRONT_EVERY`] ago.
    pub fn front_due(&self, id: u64, size: (u32, u32), now: Instant) -> bool {
        let Some((made_for, made)) = self.front else {
            return true;
        };
        !self.fits(id, size)
            || made_for != id
            || (self.stale && now.saturating_duration_since(made) >= FRONT_EVERY)
    }

    /// Shrink `scene`, the frame the front desktop `id` was painted in.
    pub fn shrink_front(
        &mut self,
        id: u64,
        scene: &Scene,
        (crop, size): (Crop, (u32, u32)),
        now: Instant,
    ) {
        self.shrink(id, scene, (crop, size), now);
        self.front = Some((id, now));
        self.stale = false;
    }

    /// Shrink `scene`'s `crop` to desktop `id`'s thumbnail, `size` big.
    pub fn shrink(
        &mut self,
        id: u64,
        scene: &Scene,
        (crop, size): (Crop, (u32, u32)),
        now: Instant,
    ) {
        let (shrinker, pixels) = (&mut self.shrinker, &mut self.pixels);
        text::with(|text| shrinker.shrink(scene, text.atlas(), crop, size, pixels));
        let rgba = std::mem::take(&mut self.pixels);
        match self.kept.iter_mut().find(|thumb| thumb.id == id) {
            Some(thumb) => {
                self.pixels = std::mem::replace(&mut thumb.rgba, rgba);
                thumb.size = size;
                thumb.written = true;
                thumb.made = now;
            }
            None => self.kept.push(Thumb {
                id,
                size,
                rgba,
                slot: None,
                written: true,
                made: now,
            }),
        }
    }

    /// Put every thumbnail `size` big in `atlas` that isn't there as it
    /// is now. Whether the atlas started over meanwhile, which leaves
    /// the glyphs of frames laid out before pointing at other pixels.
    pub fn upload(&mut self, atlas: &mut Atlas, size: (u32, u32)) -> bool {
        if self.refused == Some(size) {
            return false;
        }
        let start = atlas.generation();
        for _ in 0..2 {
            let generation = atlas.generation();
            for thumb in self.kept.iter_mut().filter(|thumb| thumb.size == size) {
                thumb.store(atlas, generation);
            }
            if atlas.generation() == generation {
                return generation != start;
            }
        }
        // They started the atlas over twice: they don't fit together.
        tracing::warn!(?size, "the overview's thumbnails don't fit in the atlas");
        self.refused = Some(size);
        for thumb in &mut self.kept {
            thumb.slot = None;
        }
        true
    }

    /// The quad drawing desktop `id`'s thumbnail with its top left
    /// corner at `(x, y)`, `alpha` opaque, when it has one `size` big in
    /// the atlas of `generation`.
    pub fn quad(
        &self,
        id: u64,
        size: (u32, u32),
        (x, y): (i32, i32),
        alpha: u8,
        generation: u64,
    ) -> Option<Quad> {
        let thumb = self.get(id).filter(|thumb| thumb.size == size)?;
        let (slot, made) = thumb.slot?;
        (made == generation).then_some(Quad {
            x,
            y,
            w: slot.w,
            h: slot.h,
            color: [255, 255, 255, alpha],
            fill: Fill::Image,
            u: slot.u,
            v: slot.v,
            radius: 0,
            motion: Motion::Still,
        })
    }

    fn get(&self, id: u64) -> Option<&Thumb> {
        self.kept.iter().find(|thumb| thumb.id == id)
    }
}
