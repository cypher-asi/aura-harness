//! A list: a scrolling column of [`ListRow`]s with a selection. Up,
//! Down, Home and End move the selection, past disabled rows, and
//! scroll it into view; Enter activates it; the wheel scrolls; a click
//! on a row selects and activates it. Its viewport is its bounds and its
//! content the rows' heights in the last frame, on a [`Scroll`] on the
//! theme's standard motion. Its look comes from the `list` rules and the
//! rows' own.

mod style;
mod view;

#[cfg(test)]
mod tests;

pub use style::{rules, CLASS, ROWS};

use crate::behavior::{Interaction, Scroll};
use crate::event::KeyCode;
use crate::kit::list_row::{ListRow, ListRowProps};
use crate::{Component, Cx, Event, Key, Keyed, Node, ViewCx};
use std::time::Instant;

/// What a list shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ListProps {
    pub key: Key,
    /// Its rows, top to bottom; each is keyed by the list
    /// ([`Self::row_key`]), whatever key it is given
    pub rows: Vec<ListRowProps>,
}

impl ListProps {
    /// A list keyed `key` of `rows`.
    #[must_use]
    pub fn new(key: impl Into<Key>, rows: Vec<ListRowProps>) -> Self {
        Self {
            key: key.into(),
            rows,
        }
    }

    /// The key of row `index`: `<list key>/<index>`.
    #[must_use]
    pub fn row_key(&self, index: usize) -> Key {
        self.key.child(index)
    }

    /// Row `index`'s props, keyed by the list.
    #[must_use]
    pub fn row(&self, index: usize) -> Option<ListRowProps> {
        self.rows.get(index).map(|row| ListRowProps {
            key: self.row_key(index),
            ..row.clone()
        })
    }

    /// Whether row `index` is there and takes input.
    #[must_use]
    pub fn is_enabled(&self, index: usize) -> bool {
        self.rows.get(index).is_some_and(|row| !row.disabled)
    }
}

impl Keyed for ListProps {
    fn key(&self) -> &Key {
        &self.key
    }
}

/// What a list remembers.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ListState {
    /// Its scroll; `None` until its first update makes it on the theme's
    /// motion ([`Cx::motion`])
    pub scroll: Option<Scroll>,
    /// The selected row's index
    pub selected: Option<usize>,
    /// Each row's hover, press and selection
    pub rows: Vec<Interaction>,
}

impl ListState {
    /// How far it is scrolled at `now`.
    #[must_use]
    pub fn offset(&self, now: Instant) -> f32 {
        self.scroll.map_or(0.0, |scroll| scroll.offset(now))
    }
}

/// What a list tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListMessage {
    /// The selection moved to this row
    Selected(usize),
    /// This row was activated: clicked, or Enter while selected
    Activated(usize),
}

/// The list component.
pub struct List;

impl Component for List {
    type Props = ListProps;
    type State = ListState;
    type Message = ListMessage;

    /// Pointer events are forwarded to the rows at their bounds in `cx`'s
    /// frame ([`Cx::forward`]), only while the pointer is over the list.
    fn update(
        props: &ListProps,
        state: &mut ListState,
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<ListMessage> {
        let heights = row_heights(props, cx);
        let scroll = state.scroll.get_or_insert_with(|| Scroll::new(cx.motion()));
        if let Some(heights) = &heights {
            scroll.set_extent(cx.bounds.h, heights.iter().sum());
        }
        state.rows.resize(props.rows.len(), Interaction::default());
        state.selected = state.selected.filter(|&i| i < props.rows.len());
        let message = match event {
            Event::Key(key) if !key.modifiers.any() => {
                on_key(props, state, key.code, heights.as_deref(), cx.now)
            }
            Event::Wheel { .. } => {
                scroll.handle(event, cx.bounds, cx.now);
                None
            }
            Event::PointerMove(_)
            | Event::PointerDown { .. }
            | Event::PointerUp { .. }
            | Event::PointerLeave => on_pointer(props, state, event, cx),
            _ => None,
        };
        sync(props, state);
        message
    }

    fn view(props: &ListProps, state: &ListState, cx: &ViewCx<'_>) -> Node {
        view::view(props, state, cx)
    }
}

/// Each row's height in `cx`'s frame; `None` without a frame.
fn row_heights(props: &ListProps, cx: &Cx<'_>) -> Option<Vec<f32>> {
    let frame = cx.frame?;
    Some(
        (0..props.rows.len())
            .map(|index| frame.bounds(&props.row_key(index)).h)
            .collect(),
    )
}

/// The rows' interactions told which is disabled and which selected.
fn sync(props: &ListProps, state: &mut ListState) {
    for (index, (row, interaction)) in props.rows.iter().zip(&mut state.rows).enumerate() {
        interaction.set_disabled(row.disabled);
        interaction.set_selected(state.selected == Some(index));
    }
}

/// A key: move the selection and scroll it into view, or activate it.
fn on_key(
    props: &ListProps,
    state: &mut ListState,
    code: KeyCode,
    heights: Option<&[f32]>,
    now: Instant,
) -> Option<ListMessage> {
    let len = props.rows.len();
    let enabled = |index: &usize| props.is_enabled(*index);
    let target = match code {
        KeyCode::Enter => {
            return state.selected.filter(enabled).map(ListMessage::Activated);
        }
        KeyCode::Down => (state.selected.map_or(0, |i| i + 1)..len).find(enabled),
        KeyCode::Up => (0..state.selected.unwrap_or(len)).rev().find(enabled),
        KeyCode::Home => (0..len).find(enabled),
        KeyCode::End => (0..len).rev().find(enabled),
        _ => None,
    }?;
    if let (Some(scroll), Some(heights)) = (state.scroll.as_mut(), heights) {
        let start = heights.iter().take(target).sum();
        let len = heights.get(target).copied().unwrap_or_default();
        scroll.into_view(start, len, now);
    }
    let changed = state.selected != Some(target);
    state.selected = Some(target);
    changed.then_some(ListMessage::Selected(target))
}

/// A pointer event, forwarded to every row; outside the list the rows
/// see the pointer leave, as what shows of them is cut to the list. A
/// row clicked is selected and activated.
fn on_pointer(
    props: &ListProps,
    state: &mut ListState,
    event: &Event,
    cx: &Cx<'_>,
) -> Option<ListMessage> {
    let inside = event.position().is_some_and(|at| cx.bounds.contains(at));
    let seen = if inside {
        event.clone()
    } else {
        Event::PointerLeave
    };
    let mut activated = None;
    for (index, interaction) in state.rows.iter_mut().enumerate() {
        let Some(row) = props.row(index) else {
            continue;
        };
        if cx.forward::<ListRow>(&row, interaction, &seen).is_some() {
            activated = Some(index);
        }
    }
    let index = activated?;
    state.selected = Some(index);
    Some(ListMessage::Activated(index))
}
