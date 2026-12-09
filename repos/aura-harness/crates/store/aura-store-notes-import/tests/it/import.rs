use crate::fixture::textcat;
use aura_core_notes::chats::ChatRole;
use aura_core_notes::{EntityKey, EntityKind};
use aura_store_db::notes::{NoteChatArchive, NoteEntityStore};
use aura_store_db::RocksStore;
use aura_store_notes_import::{import, TextcatHome};
use std::collections::BTreeMap;
use std::path::Path;

fn home_of(fx: &crate::fixture::Textcat) -> TextcatHome {
    TextcatHome::in_dir(&fx.home(), None).unwrap()
}

#[test]
fn the_home_is_found_with_its_databases() {
    let fx = textcat();
    let home = home_of(&fx);
    assert!(home.entities.is_some() && home.chats.is_some());
    assert!(
        TextcatHome::in_dir(fx.dir.path(), None).is_none(),
        "no settings there"
    );
}

#[test]
fn roots_and_editor_settings_are_read() {
    let fx = textcat();
    let read = import(&home_of(&fx), &fx.roots(), 5).unwrap();
    assert_eq!(read.settings.roots, [fx.notes()]);
    assert_eq!(read.settings.last_open_file, Some(fx.notes().join("a.md")));
    assert_eq!(read.settings.notes.editor.font_size, 16);
    assert_eq!(
        read.settings.notes.sidekick.model.as_deref(),
        Some("claude-sonnet-4-5")
    );
}

#[test]
fn entity_fields_land_in_note_entities() {
    let fx = textcat();
    let read = import(&home_of(&fx), &fx.roots(), 5).unwrap();
    let labels: Vec<&str> = read.entities.iter().map(|e| e.label.as_str()).collect();
    assert_eq!(labels, ["Ana Lopez", "plan"], "claude has nothing to keep");
    let ana = &read.entities[0];
    assert_eq!(ana.key, EntityKey::new(EntityKind::Person, "ana lopez"));
    assert_eq!(
        ana.fields,
        BTreeMap::from([
            ("role".to_owned(), "design lead".to_owned()),
            ("team".to_owned(), "7".to_owned()),
        ])
    );
    assert_eq!(read.entities[1].aliases, ["planning"]);

    let dir = tempfile::tempdir().unwrap();
    let store = RocksStore::open(dir.path(), false).unwrap();
    let entities = NoteEntityStore::for_store(&store);
    assert_eq!(entities.put_missing(&read.entities).unwrap(), 2);
    assert_eq!(entities.get(&ana.key).unwrap().as_ref(), Some(ana));
}

#[test]
fn chats_become_transcripts_of_notes_in_the_roots() {
    let fx = textcat();
    let read = import(&home_of(&fx), &fx.roots(), 5).unwrap();
    assert_eq!(
        read.chats.len(),
        1,
        "the chat outside every root is skipped"
    );
    assert!(read.skipped >= 2, "the outside chat and the unknown kind");
    let chat = &read.chats[0];
    assert_eq!(chat.note.to_string(), "notes:a.md");
    assert_eq!(chat.title, "About A");
    let turns: Vec<(ChatRole, &str)> = chat
        .turns
        .iter()
        .map(|t| (t.role, t.text.as_str()))
        .collect();
    assert_eq!(
        turns,
        [(ChatRole::User, "Hi"), (ChatRole::Assistant, "Hello")]
    );
    assert_eq!(chat.turns[0].attached_name.as_deref(), Some("a.md"));
    assert_eq!(chat.turns[1].tools, None);

    let dir = tempfile::tempdir().unwrap();
    let store = RocksStore::open(dir.path(), false).unwrap();
    let archive = NoteChatArchive::for_store(&store);
    assert_eq!(archive.import(&read.chats).unwrap(), 1);
    assert_eq!(archive.import(&read.chats).unwrap(), 0, "once");
}

fn snapshot(dir: &Path) -> BTreeMap<String, (Vec<u8>, std::time::SystemTime)> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
            (name, (std::fs::read(&path).unwrap(), modified))
        })
        .collect()
}

#[test]
fn textcats_files_are_never_written() {
    let fx = textcat();
    let before = snapshot(&fx.home());
    let notes_before = snapshot(&fx.notes());
    import(&home_of(&fx), &fx.roots(), 5).unwrap();
    assert_eq!(snapshot(&fx.home()), before);
    assert_eq!(snapshot(&fx.notes()), notes_before);
}

#[test]
fn a_broken_settings_file_fails_the_import() {
    let fx = textcat();
    std::fs::write(fx.home().join("settings.json"), "{not json").unwrap();
    assert!(import(&home_of(&fx), &fx.roots(), 5).is_err());
}
