//! The thumbnails, by desktop: their pixels, kept on the CPU, and where
//! each is in the atlas.
//!
//! Every desktop has one at the size of a desktop behind the front
//! ([`super::layout::Row::thumb`]); the desktop in front has a second,
//! larger one ([`super::layout::Row::front_thumb`]), made from the same
//! frame. There is one large thumbnail at a time: a desktop that comes in
//! front writes over the last one's. A desktop leaving the front so still
//! has a picture at the size it shrinks to, and the row only ever needs
//! a picture scaled for the two slots the front is gliding between.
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

/// The sizes of a desktop behind the front one's thumbnail and of the
/// desktop in front's, width and height.
pub type Sizes = ((u32, u32), (u32, u32));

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
    fn new(id: u64, size: (u32, u32), rgba: Vec<u8>, now: Instant) -> Self {
        Self {
            id,
            size,
            rgba,
            slot: None,
            written: true,
            made: now,
        }
    }

    /// Make it desktop `id`'s picture `rgba`, `size` big, made `now`.
    /// The pixels it had, for the next picture to be made in.
    fn replace(&mut self, id: u64, size: (u32, u32), rgba: Vec<u8>, now: Instant) -> Vec<u8> {
        self.id = id;
        self.size = size;
        self.written = true;
        self.made = now;
        std::mem::replace(&mut self.rgba, rgba)
    }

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

    /// The quad drawing it at its own size with its top left corner at
    /// `(x, y)`, when it is in the atlas of `generation`.
    fn quad(&self, (x, y): (i32, i32), generation: u64) -> Option<Quad> {
        let (slot, made) = self.slot?;
        (made == generation).then_some(Quad {
            x,
            y,
            w: slot.w,
            h: slot.h,
            color: [u8::MAX; 4],
            fill: Fill::Image,
            u: slot.u,
            v: slot.v,
            radius: 0,
            motion: Motion::Still,
        })
    }
}

/// Every desktop's thumbnail, and what the front one was made from.
#[derive(Default)]
pub struct Thumbs {
    /// A thumbnail per desktop, at the size of one behind the front
    kept: Vec<Thumb>,
    /// The desktop in front's larger one
    big: Option<Thumb>,
    shrinker: Shrinker,
    /// The desktop the front thumbnails were last shrunk for, and when
    front: Option<(u64, Instant)>,
    /// The desktop in front was painted since
    stale: bool,
    /// Sizes whose thumbnails didn't fit in the atlas together: they are
    /// not stored again, and show as placeholders
    refused: Option<Sizes>,
    pixels: Vec<u8>,
}

impl Thumbs {
    /// Drop the thumbnails of desktops not in `ids`.
    pub fn retain(&mut self, ids: &[u64]) {
        self.kept.retain(|thumb| ids.contains(&thumb.id));
        if self.big.as_ref().is_some_and(|big| !ids.contains(&big.id)) {
            self.big = None;
        }
    }

    /// Whether desktop `id` has a thumbnail `size` big, of those every
    /// desktop has.
    pub fn fits(&self, id: u64, size: (u32, u32)) -> bool {
        self.get(id).is_some_and(|thumb| thumb.size == size)
    }

    /// Whether desktop `id` has the larger thumbnail, `size` big.
    fn big_fits(&self, id: u64, size: (u32, u32)) -> bool {
        (self.big.as_ref()).is_some_and(|big| big.id == id && big.size == size)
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

    /// Whether the front desktop `id`'s thumbnails are to be shrunk again
    /// now: it has none these `sizes`, another desktop came in front, or
    /// it was painted since and the last was [`FRONT_EVERY`] ago.
    pub fn front_due(&self, id: u64, (small, big): Sizes, now: Instant) -> bool {
        let Some((made_for, made)) = self.front else {
            return true;
        };
        !self.fits(id, small)
            || !self.big_fits(id, big)
            || made_for != id
            || (self.stale && now.saturating_duration_since(made) >= FRONT_EVERY)
    }

    /// Shrink `scene`, the frame the front desktop `id` was painted in,
    /// to both its thumbnails, the sizes `sizes`.
    pub fn shrink_front(
        &mut self,
        id: u64,
        scene: &Scene,
        (crop, (small, big)): (Crop, Sizes),
        now: Instant,
    ) {
        self.shrink(id, scene, (crop, small), now);
        let rgba = self.shrunk(scene, crop, big);
        self.pixels = match &mut self.big {
            Some(thumb) => thumb.replace(id, big, rgba, now),
            None => {
                self.big = Some(Thumb::new(id, big, rgba, now));
                Vec::new()
            }
        };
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
        let rgba = self.shrunk(scene, crop, size);
        match self.kept.iter_mut().find(|thumb| thumb.id == id) {
            Some(thumb) => self.pixels = thumb.replace(id, size, rgba, now),
            None => self.kept.push(Thumb::new(id, size, rgba, now)),
        }
    }

    /// `scene`'s `crop` shrunk to `size`, in the pixels kept for it.
    fn shrunk(&mut self, scene: &Scene, crop: Crop, size: (u32, u32)) -> Vec<u8> {
        let (shrinker, pixels) = (&mut self.shrinker, &mut self.pixels);
        text::with(|text| shrinker.shrink(scene, text.atlas(), crop, size, pixels));
        std::mem::take(&mut self.pixels)
    }

    /// Put every thumbnail of `sizes` in `atlas` that isn't there as it
    /// is now. Whether the atlas started over meanwhile, which leaves
    /// the glyphs of frames laid out before pointing at other pixels.
    pub fn upload(&mut self, atlas: &mut Atlas, sizes: Sizes) -> bool {
        if self.refused == Some(sizes) {
            return false;
        }
        let (small, big) = sizes;
        let start = atlas.generation();
        for _ in 0..2 {
            let generation = atlas.generation();
            let behind = self.kept.iter_mut().filter(|thumb| thumb.size == small);
            let front = self.big.iter_mut().filter(|thumb| thumb.size == big);
            for thumb in behind.chain(front) {
                thumb.store(atlas, generation);
            }
            if atlas.generation() == generation {
                return generation != start;
            }
        }
        // They started the atlas over twice: they don't fit together.
        tracing::warn!(?sizes, "the overview's thumbnails don't fit in the atlas");
        self.refused = Some(sizes);
        for thumb in self.kept.iter_mut().chain(self.big.iter_mut()) {
            thumb.slot = None;
        }
        true
    }

    /// The quad drawing desktop `id`'s thumbnail with its top left
    /// corner at `at`, when it has one `size` big in the atlas of
    /// `generation`.
    pub fn quad(&self, id: u64, size: (u32, u32), at: (i32, i32), generation: u64) -> Option<Quad> {
        let big = self.big.as_ref().filter(|big| big.id == id);
        let thumb = big
            .filter(|big| big.size == size)
            .or_else(|| self.get(id).filter(|thumb| thumb.size == size))?;
        thumb.quad(at, generation)
    }

    /// The quad drawing the thumbnail of desktop `id` best scaled to
    /// another size, at the origin at its own size: the larger one when
    /// it has it, else its other one, if in the atlas of `generation`.
    pub fn scalable(&self, id: u64, generation: u64) -> Option<Quad> {
        let big = self.big.as_ref().filter(|big| big.id == id);
        big.and_then(|big| big.quad((0, 0), generation))
            .or_else(|| self.get(id)?.quad((0, 0), generation))
    }

    fn get(&self, id: u64) -> Option<&Thumb> {
        self.kept.iter().find(|thumb| thumb.id == id)
    }
}
