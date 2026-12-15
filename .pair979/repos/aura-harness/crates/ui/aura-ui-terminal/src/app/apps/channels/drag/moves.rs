//! Where a drag in CHANNELS puts what it holds, step by step.
//!
//! **A channel** follows the row under the pointer:
//!
//! - over another channel, it takes that one's place, after it going
//!   down and before it going up, and joins its section: its group, or
//!   the ungrouped channels. That moves it into, between and out of
//!   groups as well as within one;
//! - over a group's heading from above, it goes first in that group,
//!   which opens if it was folded, so the channel stays in sight;
//! - over a group's heading from below, it goes last in the section
//!   above: the group before, or the ungrouped channels for the first
//!   group. That is how it leaves a group with no ungrouped channel to
//!   drop on, and how it gets into an empty group.
//!
//! **A group** moves, its heading and its channels together, into the
//! place of the group whose block is under the pointer: after it going
//! down, before it going up. The ungrouped channels always come first,
//! so a pointer over them is over the first group.
//!
//! Invariant: a step is kept only when what moved lands under the
//! pointer; otherwise the order and the groups go back to what they were
//! before the step. Without that a tall group and a short one would swap
//! back and forth under a still pointer, and a channel dropped into a
//! folded group above would vanish from the list.
//!
//! The order within a section is the channel list's: `arrange` sorts by
//! section and is stable, so putting a channel at the list's front or end
//! puts it first or last in its new section.

use super::super::groups::ChannelGroups;
use super::super::ChannelRow;
use crate::app::reorder::order_by;
use crate::app::App;

/// Where one step of a channel drag puts the channel.
enum ChannelMove {
    /// Into the place of channel `target`, in its section
    Onto(String),
    /// First in the group, over its heading from above
    FirstIn(String),
    /// Last in the group, or among the ungrouped channels, over the next
    /// heading from below
    LastIn(Option<String>),
}

impl App {
    /// Move channel `id` to the row under screen `row` (see the module's
    /// docs). Returns `Some(true)` when it moved down, `Some(false)` up,
    /// and `None` when it did not move.
    pub(super) fn move_channel_under(&mut self, id: &str, row: u16) -> Option<bool> {
        let step = self.channel_move(id, self.channel_row_under(row)?)?;
        let before = self.layout_now();
        let mut down = None;
        self.channels.rearrange(|state| {
            let Some(from) = state.list.iter().position(|c| c.id == id) else {
                return;
            };
            let channel = state.list.remove(from);
            let (at, group) = match &step {
                ChannelMove::Onto(target) => {
                    let group = state.groups.group_of(target).map(str::to_owned);
                    let at = state.list.iter().position(|c| c.id == *target);
                    let at = at.map_or(from, |at| if at >= from { at + 1 } else { at });
                    (at, group)
                }
                ChannelMove::FirstIn(group) => {
                    state.groups.open(group);
                    (0, Some(group.clone()))
                }
                ChannelMove::LastIn(group) => (state.list.len(), group.clone()),
            };
            down = Some(match step {
                ChannelMove::Onto(_) => at > from,
                ChannelMove::FirstIn(_) => true,
                ChannelMove::LastIn(_) => false,
            });
            state.list.insert(at.min(state.list.len()), channel);
            state.groups.move_channel(id, group.as_deref());
        });
        let landed = self.channels.row_of_channel(id) == self.channel_row_under(row);
        self.keep_if(landed, before).then_some(down).flatten()
    }

    /// Move group `id`, with its channels, into the place of the group
    /// under screen `row`. Returns `Some(true)` when it moved down,
    /// `Some(false)` up, and `None` when it did not move.
    pub(super) fn move_group_under(&mut self, id: &str, row: u16) -> Option<bool> {
        let under = self.channel_row_under(row)?;
        let target = self.channels.group_at_row(under)?.to_owned();
        if target == id {
            return None;
        }
        let before = self.layout_now();
        let mut down = None;
        self.channels
            .rearrange(|state| down = state.groups.move_group(id, &target));
        let on = self.channel_row_under(row);
        let landed = on.and_then(|at| self.channels.group_at_row(at)) == Some(id);
        self.keep_if(landed, before).then_some(down).flatten()
    }

    /// Where channel `id`, on its row, goes over list row `under`; `None`
    /// over itself or a row gone.
    fn channel_move(&self, id: &str, under: usize) -> Option<ChannelMove> {
        let state = &self.channels;
        let from = state.row_of_channel(id)?;
        match state.rows.get(under)? {
            ChannelRow::Channel(at) => {
                let target = &state.list.get(*at)?.id;
                (target != id).then(|| ChannelMove::Onto(target.clone()))
            }
            ChannelRow::Group(group) if from < under => Some(ChannelMove::FirstIn(group.clone())),
            ChannelRow::Group(group) => Some(ChannelMove::LastIn(
                state.groups.previous(group).map(str::to_owned),
            )),
            ChannelRow::Setup(_) => None,
        }
    }

    /// The channels' order and the groups as they are now, to put back.
    fn layout_now(&self) -> (Vec<String>, ChannelGroups) {
        (self.channel_ids(), self.channels.groups.clone())
    }

    /// Keep the step just made when it `landed`, else put the order and
    /// groups back to `before`. Returns `landed`.
    fn keep_if(&mut self, landed: bool, before: (Vec<String>, ChannelGroups)) -> bool {
        if !landed {
            let (order, groups) = before;
            self.channels.rearrange(|state| {
                order_by(&mut state.list, &order, |channel| &channel.id);
                state.groups = groups;
            });
        }
        landed
    }
}
