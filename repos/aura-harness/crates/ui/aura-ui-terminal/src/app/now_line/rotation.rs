//! When a working member's second row reminds the user of its task, and
//! how far the line it just turned to has faded in.
//!
//! A member at work with a task title takes turns between what it is
//! doing (its info: the step, `Thinking`, `Writing`) and its title. Its
//! turn starts on the info, which shows for [`INFO_FOR`] plus the
//! member's own offset ([`offset_of`]); then the title shows for
//! [`TITLE_FOR`], the info for [`INFO_FOR`], and so on. Each turn of the
//! row fades the new line in from the background over [`FADE`], in
//! [`FADE_STEPS`] steps; the first info of a turn shows at once.
//!
//! The offset puts each member in one of [`SLOTS`] slots [`SLOT`] apart,
//! by its id, so a channel's rows turn in a loose wave rather than all at
//! once, and a member keeps its slot from one run to the next.
//!
//! Everything here is a pure function of the time the member has worked,
//! so the rotation needs no state and no frames of its own: a fade only
//! changes the row's color, on the ticks the member's spinner draws.

use std::time::Duration;

/// How long the info shows: before the first turn to the title, and in
/// each cycle after.
pub(crate) const INFO_FOR: Duration = Duration::from_secs(6);
/// How long the title shows in each cycle.
pub(crate) const TITLE_FOR: Duration = Duration::from_secs(3);
/// How long the line a row turned to takes to fade in.
pub(crate) const FADE: Duration = Duration::from_millis(400);
/// The steps the fade takes, one every `FADE / FADE_STEPS`.
pub(crate) const FADE_STEPS: usize = 4;
/// Slots of the stagger.
const SLOTS: u64 = 8;
/// Time between two slots.
const SLOT: Duration = Duration::from_millis(250);

/// What a working member's row shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shows {
    /// What it is doing
    Info,
    /// Its task title
    Title,
}

/// Where a member's rotation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Phase {
    pub shows: Shows,
    /// Steps of [`FADE_STEPS`] the line has faded in: 0 is the
    /// background, [`FADE_STEPS`] its own color
    pub faded: usize,
}

impl Phase {
    /// Whether the line is drawn in its own color.
    pub(crate) const fn still(&self) -> bool {
        self.faded >= FADE_STEPS
    }
}

/// The member `agent`'s offset into the rotation: one of [`SLOTS`]
/// slots, picked by an FNV-1a hash of its id, the same on every run.
pub(crate) fn offset_of(agent: &str) -> Duration {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in agent.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    SLOT * u32::try_from(hash % SLOTS).unwrap_or(0)
}

/// What a member with `offset` that has worked for `worked` shows, and
/// how far that line has faded in.
pub(crate) fn phase(worked: Duration, offset: Duration) -> Phase {
    let Some(since) = worked.checked_sub(INFO_FOR + offset) else {
        return Phase {
            shows: Shows::Info,
            faded: FADE_STEPS,
        };
    };
    let cycle = (TITLE_FOR + INFO_FOR).as_millis();
    let into = Duration::from_millis(u64::try_from(since.as_millis() % cycle).unwrap_or(0));
    let (shows, turned) = match into.checked_sub(TITLE_FOR) {
        None => (Shows::Title, into),
        Some(turned) => (Shows::Info, turned),
    };
    Phase {
        shows,
        faded: faded(turned),
    }
}

/// Fade steps taken `since` the row turned.
fn faded(since: Duration) -> usize {
    let step = (FADE / u32::try_from(FADE_STEPS).unwrap_or(1)).as_millis();
    usize::try_from(since.as_millis() / step.max(1))
        .unwrap_or(FADE_STEPS)
        .min(FADE_STEPS)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn a_turn_shows_its_info_then_its_title_then_its_info_again() {
        let offset = ms(500);
        let cases = [
            (ms(0), Shows::Info),
            (ms(3_000), Shows::Info),
            (ms(6_499), Shows::Info),
            (ms(6_500), Shows::Title),
            (ms(9_499), Shows::Title),
            (ms(9_500), Shows::Info),
            (ms(15_499), Shows::Info),
            (ms(15_500), Shows::Title),
            (ms(18_500), Shows::Info),
        ];
        for (worked, shows) in cases {
            assert_eq!(phase(worked, offset).shows, shows, "at {worked:?}");
        }
    }

    #[test]
    fn a_turns_first_info_shows_at_once() {
        for worked in [ms(0), ms(50), ms(350), ms(5_999)] {
            assert!(phase(worked, Duration::ZERO).still(), "at {worked:?}");
        }
    }

    #[test]
    fn each_turn_fades_in_over_four_steps() {
        // To the title at 6 s, back to the info at 9 s.
        for flip in [ms(6_000), ms(9_000), ms(15_000)] {
            let cases = [
                (0, 0),
                (99, 0),
                (100, 1),
                (200, 2),
                (300, 3),
                (400, 4),
                (2_000, 4),
            ];
            for (after, faded) in cases {
                let worked = flip + ms(after);
                assert_eq!(
                    phase(worked, Duration::ZERO).faded,
                    faded,
                    "{after} ms after {flip:?}"
                );
            }
        }
    }

    #[test]
    fn offsets_stay_in_their_slots_and_spread_the_members() {
        let ids: Vec<String> = (0..32).map(|i| format!("{i:032x}")).collect();
        let offsets: Vec<Duration> = ids.iter().map(|id| offset_of(id)).collect();
        for offset in &offsets {
            assert!(*offset < SLOT * 8, "{offset:?}");
            assert_eq!(offset.as_millis() % SLOT.as_millis(), 0);
        }
        let mut slots = offsets.clone();
        slots.sort();
        slots.dedup();
        assert!(slots.len() > 4, "{slots:?}");
        assert_eq!(offset_of(&ids[3]), offsets[3], "the same every time");
    }

    #[test]
    fn a_later_slot_turns_later() {
        assert_eq!(phase(ms(6_100), ms(250)).shows, Shows::Info);
        assert_eq!(phase(ms(6_250), ms(250)).shows, Shows::Title);
    }
}
