//! The list's node tree.

use super::style::{CLASS, ROWS};
use super::{ListProps, ListState};
use crate::geom::Point;
use crate::kit::list_row::ListRow;
use crate::{Component, Node, State, ViewCx};

/// A column under the `list` class, filling the room it is given and
/// cutting what it holds to its box: inside, the rows' column moved up
/// by the scroll's offset at `cx.now`, the selected row selected.
pub(super) fn view(props: &ListProps, state: &ListState, cx: &ViewCx<'_>) -> Node {
    Node::column()
        .key(&props.key)
        .class(CLASS)
        .fill_width()
        .fill_height()
        .clip()
        .child(
            Node::column()
                .class(ROWS)
                .offset(Point::new(0.0, -state.offset(cx.now)))
                .children(rows(props, state, cx)),
        )
}

/// Each row's view, keyed by the list, the selected one selected.
fn rows(props: &ListProps, state: &ListState, cx: &ViewCx<'_>) -> Vec<Node> {
    (0..props.rows.len())
        .filter_map(|index| {
            let row = props.row(index)?;
            let interaction = state.rows.get(index).copied().unwrap_or_default();
            let selected = state.selected == Some(index);
            Some(ListRow::view(&row, &interaction, cx).state(State::Selected, selected))
        })
        .collect()
}
