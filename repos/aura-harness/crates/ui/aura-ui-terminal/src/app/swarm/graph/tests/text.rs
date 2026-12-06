//! What the graph's boxes and slots say: wrapped rows, the detail under
//! a slot's state, and the columns each takes.

use super::graph_with;
use crate::app::swarm::graph::model::{Slot, SlotFill, SlotState};
use crate::app::swarm::graph::text::{measure, slot_detail, wrap, DETAIL_ROWS};
use unicode_width::UnicodeWidthStr;

#[test]
fn wrap_breaks_at_spaces_and_cuts_with_an_ellipsis() {
    let cases: [(&str, u16, usize, &[&str]); 7] = [
        ("", 10, 4, &[]),
        ("short", 10, 4, &["short"]),
        ("one two three", 7, 4, &["one two", "three"]),
        ("a b c d e f", 3, 2, &["a b", "c …"]),
        ("abcdefghij", 4, 4, &["abcd", "efgh", "ij"]),
        ("← CO · Click run", 8, 4, &["← CO ·", "Click", "run"]),
        ("anything", 0, 4, &[]),
    ];
    for (text, width, rows, want) in cases {
        let got = wrap(text, width, rows);
        assert_eq!(got, want, "{text:?} in {width}");
        assert!(got.len() <= rows, "{got:?}");
        for row in &got {
            assert!(
                row.width() <= usize::from(width),
                "{row:?} wider than {width}"
            );
        }
    }
    let long = "word ".repeat(100);
    let rows = wrap(&long, 20, DETAIL_ROWS);
    assert_eq!(rows.len(), DETAIL_ROWS);
    assert!(rows[DETAIL_ROWS - 1].ends_with('…'));
}

fn slot(fill: SlotFill, word: Option<&str>, parent: Option<&str>) -> Slot {
    Slot {
        fill,
        code: "R1".into(),
        who: "rust-engineer".into(),
        state: SlotState::Idle,
        word: word.map(str::to_owned),
        depth: 0,
        parent_code: parent.map(str::to_owned),
    }
}

#[test]
fn a_detail_names_who_runs_it_and_never_says_the_state_again() {
    let line = |text: &'static str| move |_: usize| Some(text.to_owned());
    let node = || SlotFill::Node(0);
    assert_eq!(
        slot_detail(
            &slot(node(), None, Some("LE")),
            &line("Footer · building 2/5")
        ),
        "← LE · Footer · building 2/5"
    );
    assert_eq!(slot_detail(&slot(node(), None, None), &line("Idle")), "");
    assert_eq!(
        slot_detail(&slot(node(), None, Some("CO")), &line("Idle")),
        "← CO"
    );
    let working = Slot {
        state: SlotState::Working,
        ..slot(node(), None, None)
    };
    assert_eq!(slot_detail(&working, &line("Working…")), "");
    let note = SlotFill::Note {
        line: "not in the merge queue yet".into(),
    };
    assert_eq!(
        slot_detail(&slot(note, Some("not shipped"), None), &|_| None),
        "not in the merge queue yet"
    );
}

#[test]
fn measure_gives_each_box_and_slot_its_columns() {
    let graph = graph_with(&super::split_places(), None);
    let texts = measure(&graph, &|_| Some("Footer".to_owned()));
    assert_eq!(texts.len(), graph.machines.len());
    for (text, machine) in texts.iter().zip(&graph.machines) {
        assert_eq!(text.slots.len(), machine.slots.len());
        let status = machine.status.as_ref().map_or(0, |s| s.width() + 3);
        assert_eq!(usize::from(text.title), 3 + machine.name.width() + status);
        for (words, slot) in text.slots.iter().zip(&machine.slots) {
            assert_eq!(usize::from(words.status), slot.said().width());
            let head = [slot.code.width(), slot.who.width()];
            let gap = if head.contains(&0) { 0 } else { 2 };
            assert_eq!(usize::from(words.head), head[0] + gap + head[1]);
            assert_eq!(words.indent, u16::try_from(slot.depth * 2).unwrap());
        }
    }
}
