use crate::support::{note, path, Fixture};
use aura_core_notes::{EntityKey, EntityKind, NoteRef, RootId};
use aura_store_notes::files::digest;
use aura_store_notes::index::NoteIndex;

fn index_with(texts: &[(&str, &str)]) -> NoteIndex {
    let mut index = NoteIndex::new(["claude".to_owned(), "sidekick".to_owned()]);
    for (p, text) in texts {
        index.update(&note(p), &digest(text.as_bytes()), text);
    }
    index
}

#[test]
fn a_note_is_indexed_again_only_when_its_hash_changes() {
    let mut index = NoteIndex::default();
    let a = note("a.md");
    assert!(index.update(&a, "h1", "#one"));
    assert!(!index.update(&a, "h1", "#one"));
    assert!(index.update(&a, "h2", "#two"));
    let topics: Vec<String> = index
        .entities(Some(EntityKind::Topic))
        .into_iter()
        .map(|e| e.label)
        .collect();
    assert_eq!(topics, ["two"]);
}

#[test]
fn entities_are_counted_and_agents_told_apart() {
    let index = index_with(&[
        ("a.md", "@Ana and #Plan, @ana again\n@claude: tidy"),
        ("b.md", "#plan with @sidekick"),
    ]);
    let all = index.entities(None);
    let find = |kind, canonical: &str| {
        all.iter()
            .find(|e| e.key == EntityKey::new(kind, canonical))
            .unwrap()
    };
    let ana = find(EntityKind::Person, "ana");
    assert_eq!((ana.notes, ana.mentions), (1, 2));
    assert_eq!(find(EntityKind::Topic, "plan").notes, 2);
    assert_eq!(find(EntityKind::Agent, "claude").mentions, 1);
    assert_eq!(find(EntityKind::Agent, "sidekick").notes, 1);
    assert_eq!(index.directives_to("claude").len(), 1);
}

#[test]
fn backlinks_point_at_each_mention() {
    let index = index_with(&[("a.md", "x\n#plan"), ("b.md", "#plan #plan")]);
    let links = index.backlinks(&EntityKey::new(EntityKind::Topic, "plan"));
    let at: Vec<(NoteRef, u32)> = links.into_iter().map(|l| (l.note, l.line)).collect();
    assert_eq!(
        at,
        [(note("a.md"), 1), (note("b.md"), 0), (note("b.md"), 0)]
    );
}

#[test]
fn renames_and_removals_follow_folders() {
    let mut index = index_with(&[("f/a.md", "#x"), ("f/g/b.md", "#y"), ("fa.md", "#z")]);
    index.rename(&note("f"), &note("h"));
    assert_eq!(index.resolve_link("h/a"), Some(note("h/a.md")));
    index.remove(&note("h"));
    assert_eq!(index.len(), 1, "fa.md is not in folder f");
}

#[test]
fn links_resolve_by_path_then_by_name() {
    let index = index_with(&[("work/Plan.md", ""), ("plan.md", ""), ("x/y.md", "")]);
    assert_eq!(index.resolve_link("plan"), Some(note("plan.md")));
    assert_eq!(index.resolve_link("work/plan"), Some(note("work/Plan.md")));
    assert_eq!(index.resolve_link("y"), Some(note("x/y.md")));
    assert_eq!(index.resolve_link("none"), None);
}

#[test]
fn a_scan_reads_text_notes_and_drops_gone_ones() {
    let fx = Fixture::new();
    fx.put("a.md", "#alpha");
    fx.put("b.txt", "#beta");
    fx.put("c.rs", "#gamma");
    let mut index = NoteIndex::default();
    assert_eq!(index.scan_root(fx.root()), 2);
    assert_eq!(index.scan_root(fx.root()), 0, "nothing changed");
    std::fs::remove_file(fx.root_dir().join("a.md")).unwrap();
    index.scan_root(fx.root());
    assert_eq!(index.len(), 1);
    let _ = (path("a.md"), RootId::new("home").unwrap());
}

#[test]
fn label_search_ranks_matches() {
    let index = index_with(&[("a.md", "#planning #plan #[road plan]")]);
    let found: Vec<String> = index
        .search_labels("plan", 10)
        .into_iter()
        .map(|e| e.label)
        .collect();
    assert_eq!(found, ["plan", "planning", "road plan"]);
}

/// Measures a scan of 10,000 small notes (the plan's check on large
/// folders). Run with `--ignored` to see the time.
#[test]
#[ignore = "a measurement, not a check"]
fn scan_ten_thousand_notes() {
    let fx = Fixture::new();
    for n in 0..10_000 {
        fx.put(
            &format!("f{}/n{n}.md", n % 100),
            format!("# Note {n}\n#topic{} @person{}\n", n % 50, n % 30),
        );
    }
    let mut index = NoteIndex::default();
    let started = std::time::Instant::now();
    assert_eq!(index.scan_root(fx.root()), 10_000);
    println!("first scan: {:?}", started.elapsed());
    let started = std::time::Instant::now();
    index.scan_root(fx.root());
    println!("second scan: {:?}", started.elapsed());
}
