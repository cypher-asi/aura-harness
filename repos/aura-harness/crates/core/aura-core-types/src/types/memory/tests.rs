use super::*;

fn add(id: MemoryId, text: &str) -> MemoryPayload {
    MemoryPayload::new(
        MemoryChange::Add {
            id,
            text: text.into(),
            tags: vec!["build".into()],
        },
        MemoryAuthor::Agent {
            agent: AgentId::new([1; 32]),
        },
        Some(Hash::from_content(b"prompt")),
        10,
    )
}

fn change(change: MemoryChange, at_ms: u64) -> MemoryPayload {
    MemoryPayload::new(change, MemoryAuthor::User, None, at_ms)
}

#[test]
fn payloads_and_memories_survive_a_serde_round_trip() {
    let id = MemoryId::generate();
    let payloads = [
        add(id, "The build needs cargo 1.85"),
        change(
            MemoryChange::Edit {
                id,
                text: Some("new".into()),
                tags: None,
            },
            11,
        ),
        change(MemoryChange::Remove { id }, 12),
        MemoryPayload::new(
            MemoryChange::Import {
                source: "legacy-facts".into(),
                memories: vec![ImportedMemory {
                    id,
                    text: "k: v".into(),
                    tags: vec![],
                    created_ms: 3,
                    migrated_from: Some("ab".into()),
                }],
            },
            MemoryAuthor::Migration,
            None,
            13,
        ),
    ];
    for payload in payloads {
        assert_eq!(
            MemoryPayload::from_bytes(&payload.to_bytes()),
            Some(payload)
        );
    }
    let mut book = MemoryBook::default();
    book.apply(1, &add(id, "x"));
    let memory = &book.memories[&id];
    let json = serde_json::to_string(memory).unwrap();
    assert_eq!(&serde_json::from_str::<Memory>(&json).unwrap(), memory);
    let json = serde_json::to_string(&book).unwrap();
    assert_eq!(serde_json::from_str::<MemoryBook>(&json).unwrap(), book);
}

#[test]
fn another_system_payload_is_not_a_memory() {
    let placement = crate::types::PlacementPayload::new(
        crate::types::Placement::Local,
        crate::types::Placement::Cloud,
        None,
    );
    assert_eq!(MemoryPayload::from_bytes(&placement.to_bytes()), None);
    let tx = crate::Transaction::memory(AgentId::new([1; 32]), &add(MemoryId::generate(), "x"));
    assert!(tx.memory_payload().is_some());
}

#[test]
fn add_edit_and_remove_fold_and_keep_who_and_when() {
    let id = MemoryId::generate();
    let mut book = MemoryBook::default();
    assert_eq!(book.apply(1, &add(id, "  First  ")).written, [id]);
    assert_eq!(book.memories[&id].text, "First", "trimmed");
    let edit = MemoryChange::Edit {
        id,
        text: Some("Second".into()),
        tags: None,
    };
    book.apply(2, &change(edit, 20));
    let memory = &book.memories[&id];
    assert_eq!(
        (memory.text.as_str(), memory.created_seq, memory.changed_seq),
        ("Second", 1, 2)
    );
    assert_eq!(memory.tags, ["build"], "tags kept");
    assert_eq!(memory.changed_by, MemoryAuthor::User);
    assert_eq!(
        book.apply(3, &change(MemoryChange::Remove { id }, 30))
            .removed,
        [id]
    );
    assert!(book.memories.is_empty());
}

#[test]
fn changes_it_cant_apply_are_ignored_so_any_log_folds() {
    let id = MemoryId::generate();
    let mut book = MemoryBook::default();
    let edit_missing = MemoryChange::Edit {
        id,
        text: Some("x".into()),
        tags: None,
    };
    assert!(book.apply(1, &change(edit_missing, 1)).is_ignored());
    assert!(book
        .apply(2, &change(MemoryChange::Remove { id }, 2))
        .is_ignored());
    assert!(book.apply(3, &add(id, "   ")).is_ignored(), "empty text");
    assert!(book
        .apply(4, &add(id, &"x".repeat(MAX_MEMORY_CHARS + 1)))
        .is_ignored());
    book.apply(5, &add(id, "ok"));
    assert!(book.apply(6, &add(id, "again")).is_ignored(), "id exists");
    let too_many_tags = MemoryChange::Edit {
        id,
        text: None,
        tags: Some(vec!["t".into(); MAX_MEMORY_TAGS + 1]),
    };
    assert!(book.apply(7, &change(too_many_tags, 7)).is_ignored());
    assert_eq!(book.memories[&id].text, "ok");
}

#[test]
fn an_agent_holds_at_most_the_cap_and_an_import_applies_once() {
    let mut book = MemoryBook::default();
    for seq in 0..MAX_MEMORIES as u64 {
        book.apply(seq + 1, &add(MemoryId::generate(), "m"));
    }
    let extra = MemoryId::generate();
    assert_eq!(
        book.check(&add(extra, "m").change),
        Err(MemoryRefusal::Full)
    );
    assert!(book.apply(9_999, &add(extra, "m")).is_ignored());

    let mut book = MemoryBook::default();
    let import = |id| {
        MemoryPayload::new(
            MemoryChange::Import {
                source: "legacy".into(),
                memories: vec![ImportedMemory {
                    id,
                    text: "k: v".into(),
                    tags: vec![],
                    created_ms: 5,
                    migrated_from: None,
                }],
            },
            MemoryAuthor::Migration,
            None,
            50,
        )
    };
    let first = book.apply(1, &import(MemoryId::generate()));
    assert_eq!(first.imported.as_deref(), Some("legacy"));
    let memory = book.memories.values().next().unwrap();
    assert_eq!(
        (memory.created_ms, memory.changed_ms),
        (5, 50),
        "its own time kept"
    );
    assert!(book.apply(2, &import(MemoryId::generate())).is_ignored());
    assert_eq!(book.memories.len(), 1);
}

#[test]
fn the_fold_is_deterministic() {
    let ids: Vec<MemoryId> = (0..20).map(|_| MemoryId::generate()).collect();
    let log: Vec<MemoryPayload> = ids
        .iter()
        .enumerate()
        .flat_map(|(n, id)| {
            let mut entries = vec![add(*id, &format!("m{n}"))];
            if n % 3 == 0 {
                entries.push(change(MemoryChange::Remove { id: *id }, 1));
            }
            entries
        })
        .collect();
    let fold = || {
        let mut book = MemoryBook::default();
        for (seq, payload) in (1u64..).zip(&log) {
            book.apply(seq, payload);
        }
        book
    };
    assert_eq!(fold(), fold());
    assert_eq!(fold().memories.len(), 20 - 7);
}
