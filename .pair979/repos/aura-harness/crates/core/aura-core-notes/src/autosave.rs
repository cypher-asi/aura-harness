//! When an edited note is written, as textcat's scheduler does it: after
//! [`IDLE`] without typing, or at most [`MAX_WAIT`] after the first
//! unsaved edit while typing goes on, and at once when the note is left
//! ([`Autosave::flush`]). One write is in flight at a time; edits made
//! during it make the note dirty again. A conflict with the disk pauses
//! writing until the user settles it.
//!
//! The schedule is told the time: it reads no clock, so it is tested on
//! a fixed one, and the session drives it from its own timer.

use std::time::{Duration, Instant};

/// Quiet time after the last edit before a write.
pub const IDLE: Duration = Duration::from_millis(500);
/// Longest an edit waits for a write while typing goes on.
pub const MAX_WAIT: Duration = Duration::from_secs(2);

/// Why writing is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// The file changed on disk in a way that conflicts with the edits
    Conflict,
    /// The note can't be written (read-only, binary)
    ReadOnly,
}

/// One note's write schedule.
#[derive(Debug, Clone, Default)]
pub struct Autosave {
    /// Bumped by each edit
    edits: u64,
    /// The edit count the file on disk holds
    saved: u64,
    /// The edit count of the write in flight
    writing: Option<u64>,
    /// When the oldest unsaved edit was made
    dirty_since: Option<Instant>,
    /// When the last edit was made
    last_edit: Option<Instant>,
    hold: Option<Hold>,
}

/// A write to make: the session writes the text it holds now and reports
/// back with [`Autosave::written`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Write {
    /// Which edit the write covers
    pub through: u64,
}

impl Autosave {
    /// The text changed at `now`.
    pub fn edited(&mut self, now: Instant) {
        self.edits += 1;
        self.dirty_since.get_or_insert(now);
        self.last_edit = Some(now);
    }

    /// Whether some edit isn't on disk yet.
    #[must_use]
    pub const fn is_dirty(&self) -> bool {
        self.edits != self.saved
    }

    /// Whether a write is in flight.
    #[must_use]
    pub const fn is_writing(&self) -> bool {
        self.writing.is_some()
    }

    /// Why writing is held, if it is.
    #[must_use]
    pub const fn hold(&self) -> Option<Hold> {
        self.hold
    }

    /// When the next write is due, for the session's timer; `None` when
    /// nothing waits or writing can't start now.
    #[must_use]
    pub fn due(&self) -> Option<Instant> {
        if !self.is_dirty() || self.writing.is_some() || self.hold.is_some() {
            return None;
        }
        let idle = self.last_edit? + IDLE;
        let cap = self.dirty_since? + MAX_WAIT;
        Some(idle.min(cap))
    }

    /// The write to start at `now`, if one is due.
    pub fn poll(&mut self, now: Instant) -> Option<Write> {
        let due = self.due()?;
        (now >= due).then(|| self.start())
    }

    /// The write to start at once, as the note is left, the app goes to
    /// the background or it quits: whatever is unsaved, if writing isn't
    /// held or already running.
    pub fn flush(&mut self) -> Option<Write> {
        let ready = self.is_dirty() && self.writing.is_none() && self.hold.is_none();
        ready.then(|| self.start())
    }

    fn start(&mut self) -> Write {
        self.writing = Some(self.edits);
        Write {
            through: self.edits,
        }
    }

    /// The write `write` ended at `now`; `ok` says whether the file holds
    /// it. A failed write leaves the edits unsaved and is tried again
    /// after [`IDLE`].
    pub fn written(&mut self, write: Write, ok: bool, now: Instant) {
        if self.writing != Some(write.through) {
            return;
        }
        self.writing = None;
        if !ok {
            self.last_edit = Some(now);
            self.dirty_since = Some(now);
            return;
        }
        self.saved = write.through;
        if self.is_dirty() {
            self.dirty_since = self.last_edit;
        } else {
            self.dirty_since = None;
        }
    }

    /// Stop writing until [`Autosave::release`].
    pub fn hold_for(&mut self, why: Hold) {
        self.hold = Some(why);
    }

    /// Writing may go on; what is unsaved is due at once.
    pub fn release(&mut self, now: Instant) {
        self.hold = None;
        if self.is_dirty() {
            self.dirty_since = Some(now.checked_sub(MAX_WAIT).unwrap_or(now));
        }
    }

    /// The editor's text was replaced by the file's (reverted, or a
    /// conflict settled for the disk): nothing is unsaved.
    pub fn reset(&mut self) {
        *self = Self {
            edits: self.edits,
            saved: self.edits,
            ..Self::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_write_comes_after_half_a_second_of_quiet() {
        let t0 = Instant::now();
        let mut save = Autosave::default();
        save.edited(t0);
        assert_eq!(save.poll(t0 + ms(499)), None);
        let write = save.poll(t0 + ms(500)).unwrap();
        assert!(save.is_writing());
        save.written(write, true, t0 + ms(510));
        assert!(!save.is_dirty());
        assert_eq!(save.due(), None);
    }

    #[test]
    fn steady_typing_still_writes_every_two_seconds() {
        let t0 = Instant::now();
        let mut save = Autosave::default();
        let mut writes = 0;
        for step in 0..60_u64 {
            let now = t0 + ms(step * 100);
            save.edited(now);
            if let Some(write) = save.poll(now) {
                writes += 1;
                save.written(write, true, now);
            }
        }
        assert_eq!(writes, 2, "at 2 s and 4 s of 6 s of typing");
        assert!(save.is_dirty());
    }

    #[test]
    fn edits_during_a_write_stay_unsaved() {
        let t0 = Instant::now();
        let mut save = Autosave::default();
        save.edited(t0);
        let write = save.flush().unwrap();
        save.edited(t0 + ms(10));
        assert_eq!(save.flush(), None, "one write at a time");
        save.written(write, true, t0 + ms(20));
        assert!(save.is_dirty());
        assert_eq!(save.due(), Some(t0 + ms(510)));
    }

    #[test]
    fn a_failed_write_is_tried_again() {
        let t0 = Instant::now();
        let mut save = Autosave::default();
        save.edited(t0);
        let write = save.flush().unwrap();
        save.written(write, false, t0 + ms(5));
        assert!(save.is_dirty());
        assert_eq!(save.due(), Some(t0 + ms(505)));
    }

    #[test]
    fn a_hold_stops_writes_until_released() {
        let t0 = Instant::now();
        let mut save = Autosave::default();
        save.edited(t0);
        save.hold_for(Hold::Conflict);
        assert_eq!(save.poll(t0 + ms(5000)), None);
        assert_eq!(save.flush(), None);
        save.release(t0 + ms(6000));
        assert!(save.poll(t0 + ms(6000)).is_some());
    }

    #[test]
    fn reset_drops_what_was_unsaved() {
        let t0 = Instant::now();
        let mut save = Autosave::default();
        save.edited(t0);
        save.hold_for(Hold::Conflict);
        save.reset();
        assert!(!save.is_dirty());
        assert_eq!(save.hold(), None);
    }
}
