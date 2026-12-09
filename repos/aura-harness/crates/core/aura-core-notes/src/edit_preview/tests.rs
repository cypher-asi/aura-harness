use super::*;

fn edit(old: std::ops::Range<usize>, new: &str) -> GhostEdit {
    GhostEdit {
        old,
        new: new.into(),
    }
}

#[test]
fn strings_cut_short_are_kept_as_far_as_they_came() {
    let read = read_partial(r#"{"command": "str_replace", "old_str": "- b", "new_str": "- B and"#);
    assert_eq!(
        read.command,
        Some(Partial {
            value: "str_replace".into(),
            complete: true
        })
    );
    assert!(read.old_str.as_ref().unwrap().complete);
    assert_eq!(
        read.new_str,
        Some(Partial {
            value: "- B and".into(),
            complete: false
        })
    );
}

#[test]
fn escapes_decode_and_a_cut_escape_stops_the_string() {
    let read = read_partial(r#"{"text": "a\nb\"c\u00e9\ud83d\ude00\"#);
    let text = read.text.unwrap();
    assert_eq!(text.value, "a\nb\"c\u{e9}\u{1f600}");
    assert!(!text.complete);
    let read = read_partial(r#"{"text": "x\u00"#);
    assert_eq!(read.text.unwrap().value, "x");
}

#[test]
fn other_values_and_keys_are_skipped() {
    let read = read_partial(
        r#"{"n": 3, "deep": {"text": "no", "a": [1, "]"]}, "command": "append", "text": "yes"}"#,
    );
    assert_eq!(read.command.unwrap().value, "append");
    assert_eq!(read.text.unwrap().value, "yes");
}

#[test]
fn nothing_is_read_from_what_is_not_an_object() {
    assert_eq!(read_partial(""), PartialEdit::default());
    assert_eq!(read_partial("[1]"), PartialEdit::default());
    assert_eq!(read_partial(r#"{"comm"#), PartialEdit::default());
}

#[test]
fn a_str_replace_shows_its_one_match_and_the_new_text_so_far() {
    let text = "- a\n- b\n- c\n";
    let args = r#"{"command":"str_replace","old_str":"- b","new_str":"- B, then"#;
    assert_eq!(ghost(text, args), Some(vec![edit(4..7, "- B, then")]));
    // Still streaming its anchor: what came of it, once it is unique.
    let args = r#"{"command":"str_replace","old_str":"- c"#;
    assert_eq!(ghost(text, args), Some(vec![edit(8..11, "")]));
    let args = r#"{"command":"str_replace","old_str":"- "#;
    assert_eq!(ghost(text, args), None, "ambiguous so far");
    let args = r#"{"command":"str_replace","old_str":"zzz","new_str":"y"}"#;
    assert_eq!(ghost(text, args), None, "no match");
}

#[test]
fn a_replace_all_waits_for_its_whole_anchor() {
    let text = "cat, cat and cat";
    let args = r#"{"command":"replace_all","old_str":"ca"#;
    assert_eq!(ghost(text, args), None);
    let args = r#"{"command":"replace_all","old_str":"cat","new_str":"dog"}"#;
    assert_eq!(
        ghost(text, args),
        Some(vec![
            edit(0..3, "dog"),
            edit(5..8, "dog"),
            edit(13..16, "dog")
        ])
    );
}

#[test]
fn an_append_goes_on_a_line_of_its_own_at_the_end() {
    let args = r#"{"command":"append","text":"- d"#;
    assert_eq!(ghost("- c", args), Some(vec![edit(3..3, "\n- d")]));
    assert_eq!(ghost("- c\n", args), Some(vec![edit(4..4, "- d")]));
    assert_eq!(ghost("", r#"{"command":"append","text":""#), None);
}

#[test]
fn no_command_or_one_still_streaming_shows_nothing() {
    assert_eq!(ghost("a", r#"{"old_str":"a","new_str":"b"}"#), None);
    assert_eq!(ghost("a", r#"{"command":"str_rep"#), None);
    assert_eq!(ghost("a", r#"{"command":"delete"}"#), None);
}

#[test]
fn the_preview_of_a_finished_call_is_what_the_edit_makes() {
    use crate::edit::{apply_edits, TextEdit};
    use crate::edit_ops::{plan, EditOp};
    let text = "one two two";
    let args = r#"{"command":"replace_all","old_str":"two","new_str":"2"}"#;
    let op: EditOp = serde_json::from_str(args).unwrap();
    let planned = apply_edits(text, &plan(text, &op).unwrap()).unwrap();
    let ghosted: Vec<TextEdit> = ghost(text, args)
        .unwrap()
        .into_iter()
        .map(|g| TextEdit::replace(g.old, g.new))
        .collect();
    assert_eq!(apply_edits(text, &ghosted).unwrap(), planned);
}
