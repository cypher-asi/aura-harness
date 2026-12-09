//! The text area's node tree: a column of the rows on screen, each a
//! row of text runs (a run per change of classes), widgets in place of
//! their hidden ranges, and the caret while focused: a block over the
//! char at the caret (a blank at a row's end), so it takes no room and
//! moving it shifts nothing.

use super::layout::{self, Piece, VisualRow};
use super::style::{CARET, CLASS, FIND_MATCH, LINE, PLACEHOLDER, SELECTION, WIDGET};
use super::{TextAreaProps, TextAreaState};
use crate::component::{CrossAlign, Cursor};
use crate::{Node, State, ViewCx};
use std::ops::Range;

pub(super) fn view(props: &TextAreaProps, state: &TextAreaState, _cx: &ViewCx<'_>) -> Node {
    let focused = state.interaction.is_focused() && !props.read_only;
    let root = Node::column()
        .key(&props.key)
        .class(CLASS)
        .variant_if(PLACEHOLDER, state.text().is_empty())
        .states(state.interaction.states())
        .state(State::Disabled, props.read_only)
        .fill_width()
        .clip()
        .hit(Cursor::Text);
    if state.text().is_empty() {
        let caret = focused.then(|| caret_node(props));
        let line = Node::row()
            .key(props.key.child("row-0"))
            .class(LINE)
            .children(caret)
            .child(Node::text(props.placeholder.clone()).key(props.key.child("placeholder")));
        return root.child(line);
    }
    let rows = state.rows(props);
    let caret_row = layout::row_of(&rows, state.caret);
    let shown = state.scroll..(state.scroll + props.rows.max(1)).min(rows.len());
    let lines = rows[shown.start.min(rows.len())..shown.end]
        .iter()
        .zip(shown.clone())
        .map(|(row, index)| {
            let caret = (focused && index == caret_row).then_some(state.caret);
            row_node(props, state, row, index, caret)
        });
    root.children(lines)
}

/// A blank block caret, where no char is under it.
fn caret_node(props: &TextAreaProps) -> Node {
    Node::text(" ").key(props.key.child("caret")).class(CARET)
}

/// Row `index`, `row`, with the caret at `caret` when it is there.
fn row_node(
    props: &TextAreaProps,
    state: &TextAreaState,
    row: &VisualRow,
    index: usize,
    caret: Option<usize>,
) -> Node {
    let mut runs = Runs::new(props, index);
    let decor = Decor::for_row(props, state, &row.range);
    let mut caret_drawn = false;
    for piece in layout::pieces(&state.buffer, props, row.range.clone()) {
        let here = caret == Some(piece.start());
        match piece {
            Piece::Char { at, c, .. } => {
                let mut classes = decor.classes(at);
                if here {
                    classes.push(CARET);
                    caret_drawn = true;
                }
                runs.push(c, classes);
            }
            Piece::Hidden { hidden, .. } => {
                runs.flush();
                if here {
                    runs.nodes.push(caret_node(props));
                    caret_drawn = true;
                }
                if let Some(widget) = &hidden.widget {
                    let key = props.key.child(format!("widget-{}", widget.id));
                    runs.nodes.push(
                        Node::text(widget.text.clone())
                            .key(key)
                            .class(widget.class)
                            .class(WIDGET),
                    );
                }
            }
        }
    }
    runs.flush();
    if caret == Some(row.range.end) && !caret_drawn {
        runs.nodes.push(caret_node(props));
    }
    Node::row()
        .key(props.key.child(format!("row-{index}")))
        .class(LINE)
        .align(CrossAlign::Center)
        .children(runs.nodes)
}

/// The spans, selection and find matches over a row.
struct Decor<'a> {
    spans: Vec<(&'a Range<usize>, &'static str)>,
    selection: Range<usize>,
    found: Vec<Range<usize>>,
}

impl<'a> Decor<'a> {
    fn for_row(props: &'a TextAreaProps, state: &TextAreaState, row: &Range<usize>) -> Self {
        let meets = |r: &Range<usize>| r.start < row.end && row.start < r.end;
        Self {
            spans: props
                .decorations
                .spans
                .iter()
                .filter(|s| meets(&s.range))
                .map(|s| (&s.range, s.class))
                .collect(),
            selection: state.selection(),
            found: state
                .find
                .matches
                .iter()
                .filter(|m| meets(m))
                .cloned()
                .collect(),
        }
    }

    fn classes(&self, at: usize) -> Vec<&'static str> {
        let mut classes: Vec<&'static str> = self
            .spans
            .iter()
            .filter(|(range, _)| range.contains(&at))
            .map(|(_, class)| *class)
            .collect();
        if self.found.iter().any(|m| m.contains(&at)) {
            classes.push(FIND_MATCH);
        }
        if self.selection.contains(&at) {
            classes.push(SELECTION);
        }
        classes
    }
}

/// Text runs being gathered for a row.
struct Runs<'a> {
    props: &'a TextAreaProps,
    row: usize,
    text: String,
    classes: Vec<&'static str>,
    nodes: Vec<Node>,
}

impl<'a> Runs<'a> {
    const fn new(props: &'a TextAreaProps, row: usize) -> Self {
        Self {
            props,
            row,
            text: String::new(),
            classes: Vec::new(),
            nodes: Vec::new(),
        }
    }

    fn push(&mut self, c: char, classes: Vec<&'static str>) {
        if classes != self.classes {
            self.flush();
            self.classes = classes;
        }
        self.text.push(if c == '\t' { ' ' } else { c });
    }

    fn flush(&mut self) {
        if self.text.is_empty() {
            return;
        }
        let key = self
            .props
            .key
            .child(format!("run-{}-{}", self.row, self.nodes.len()));
        let mut node = Node::text(std::mem::take(&mut self.text)).key(key);
        for class in &self.classes {
            node = node.class(class);
        }
        self.nodes.push(node);
    }
}
