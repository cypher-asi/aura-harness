use super::*;

#[test]
fn diffs_find_the_changed_lines() {
    let old = ["a\n", "b\n", "c\n", "d\n"];
    let new = ["a\n", "B\n", "c\n", "d\n", "e\n"];
    assert_eq!(
        diff_lines(&old, &new),
        [
            Hunk {
                base: 1..2,
                new: 1..2
            },
            Hunk {
                base: 4..4,
                new: 4..5
            },
        ]
    );
    assert!(diff_lines(&old, &old).is_empty());
}

#[test]
fn diffs_handle_moves_in_the_middle() {
    let old = ["x\n", "a\n", "b\n", "c\n", "y\n"];
    let new = ["x\n", "c\n", "a\n", "b\n", "y\n"];
    let hunks = diff_lines(&old, &new);
    let removed: usize = hunks.iter().map(|h| h.base.len()).sum();
    let added: usize = hunks.iter().map(|h| h.new.len()).sum();
    assert_eq!((removed, added), (1, 1), "{hunks:?}");
}

#[test]
fn changes_to_different_lines_both_land() {
    let base = "one\ntwo\nthree\nfour\nfive\n";
    let ours = "ONE\ntwo\nthree\nfour\nfive\n";
    let theirs = "one\ntwo\nthree\nfour\nFIVE\nsix\n";
    assert_eq!(
        merge3(base, ours, theirs),
        MergeOutcome::Clean("ONE\ntwo\nthree\nfour\nFIVE\nsix\n".into())
    );
}

#[test]
fn the_same_change_on_both_sides_lands_once() {
    let base = "a\nb\nc\n";
    let both = "a\nB\nc\n";
    assert_eq!(merge3(base, both, both), MergeOutcome::Clean(both.into()));
    let ours = "a\nB\nc\nd\n";
    assert_eq!(
        merge3(base, ours, both),
        MergeOutcome::Clean("a\nB\nc\nd\n".into())
    );
}

#[test]
fn different_changes_to_one_line_conflict() {
    let outcome = merge3("a\nb\nc\n", "a\nmine\nc\n", "a\ntheirs\nc\n");
    let MergeOutcome::Conflict(conflicts) = outcome else {
        panic!("merged");
    };
    assert_eq!(
        conflicts,
        [Conflict {
            base: 1..2,
            ours: "mine\n".into(),
            theirs: "theirs\n".into(),
        }]
    );
}

#[test]
fn one_side_unchanged_takes_the_other() {
    assert_eq!(merge3("a", "a", "b"), MergeOutcome::Clean("b".into()));
    assert_eq!(merge3("a", "b", "a"), MergeOutcome::Clean("b".into()));
}

#[test]
fn a_last_line_without_newline_merges() {
    let outcome = merge3("a\nb", "A\nb", "a\nb\nc");
    assert_eq!(outcome, MergeOutcome::Clean("A\nb\nc".into()));
}

#[test]
fn big_texts_far_apart_merge_quickly() {
    let base: String = (0..20_000).map(|n| format!("line {n}\n")).collect();
    let ours = base.replacen("line 10\n", "line ten\n", 1);
    let theirs = base.replacen("line 19990\n", "line end\n", 1);
    let MergeOutcome::Clean(merged) = merge3(&base, &ours, &theirs) else {
        panic!("conflict");
    };
    assert!(merged.contains("line ten\n") && merged.contains("line end\n"));
}

#[test]
fn text_edits_turn_one_text_into_the_other() {
    for (old, new) in [
        ("a\nb\nc\n", "a\nB\nc\nd\n"),
        ("", "x"),
        ("x", ""),
        ("same\n", "same\n"),
        ("one\ntwo", "zero\none\ntwo!"),
    ] {
        let edits = text_edits(old, new);
        assert_eq!(
            crate::edit::apply_edits(old, &edits).unwrap(),
            new,
            "{old:?}"
        );
    }
    assert!(text_edits("same", "same").is_empty());
}
