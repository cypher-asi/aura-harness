//! Serialization round-trips of every type that is stored or crosses a
//! process boundary.

use aura_core_notes::edit_ops::EditOp;
use aura_core_notes::markdown::{concealed, outline, scan};
use aura_core_notes::mentions::{directives, mentions};
use aura_core_notes::{
    EntityKey, EntityKind, FileBody, FileMeta, NotePath, NoteRef, RootId, Selection, TextChange,
    TextEdit,
};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fmt::Debug;

fn round_trip<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: &T) {
    let json = serde_json::to_string(value).unwrap();
    assert_eq!(&serde_json::from_str::<T>(&json).unwrap(), value, "{json}");
}

#[test]
fn stored_and_sent_types_round_trip() {
    let path = NotePath::new("work/plan.md").unwrap();
    round_trip(&NoteRef::new(RootId::new("home").unwrap(), path.clone()));
    let meta = FileMeta::of(path, b"# Plan\r\n", true);
    round_trip(&FileBody::of(&meta, b"# Plan\r\n"));
    round_trip(&meta);
    round_trip(&EntityKey::new(EntityKind::Topic, "Road Map"));
    round_trip(&TextChange {
        edits: vec![TextEdit::insert(0, "x")],
        selection: Selection::new(1, 1),
    });
    round_trip(&EditOp::Append { text: "x".into() });
    let text = "# T\n- [ ] #a @b [[c]]\n@d: e";
    round_trip(&mentions(text));
    round_trip(&directives(text));
    round_trip(&scan(text));
    round_trip(&concealed(text));
    round_trip(&outline(text));
}
