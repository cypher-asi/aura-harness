//! Bookkeeping kept from tick to tick: the animation frame, whether the
//! screen needs drawing again, and the alerts waiting for the bell.

use crate::alerts::AlertSettings;
use crate::pace::AnimationPace;
use std::time::Instant;

/// Animation, redraw and alert state carried between ticks.
#[derive(Debug)]
pub(crate) struct Ticks {
    /// Animation frame counter for spinners
    pub(crate) animation_frame: usize,
    /// The desktop retouches spinner, shimmer and aura quads in place, so
    /// those glyphs stay put in the cells.
    pub(crate) instanced: bool,
    /// The last step moved only those glyphs. The desktop redraws the
    /// quads it already has instead of the whole interface.
    pub(crate) motion: bool,
    /// How often the loading animation steps, as the host set it
    pub(crate) pace: AnimationPace,
    /// The last tick left its step out, at [`AnimationPace::EveryOther`]
    pub(crate) skipped: bool,
    /// Whether the screen may look different since the host last drew
    /// it; see [`super::App::take_redraw`]
    pub(crate) redraw: bool,
    /// How much highlighting was done later
    /// ([`crate::components::syntax::colored`]) before the last frame,
    /// when it drew code plain; the screen is drawn again once that moves
    pub(crate) plain: Option<u64>,
    /// Whether a tool may have changed files since the tree was read; the
    /// next tick reads it again, once however many tools finished
    pub(crate) sandbox_stale: bool,
    /// When the in-flight turn started (`None` unless processing)
    pub(crate) processing_since: Option<Instant>,
    /// Messages for the user that the terminal should ring the bell for
    pub(crate) alerts: Vec<String>,
    /// When to get the user's attention
    pub(crate) alert_settings: AlertSettings,
    /// Whether verbose mode is enabled
    pub(crate) verbose: bool,
    /// When a drag held past a list's edge last scrolled it
    pub(crate) reorder_scrolled: Option<Instant>,
    /// The wall clock in Unix seconds, when a test pinned it; `None`
    /// reads the system clock
    pub(crate) clock: Option<i64>,
}

impl Default for Ticks {
    /// Nothing animating or pending, but the first frame still to draw.
    fn default() -> Self {
        Self {
            animation_frame: 0,
            instanced: false,
            motion: false,
            pace: AnimationPace::default(),
            skipped: false,
            redraw: true,
            plain: None,
            sandbox_stale: false,
            processing_since: None,
            alerts: Vec::new(),
            alert_settings: AlertSettings::default(),
            verbose: false,
            reorder_scrolled: None,
            clock: None,
        }
    }
}
