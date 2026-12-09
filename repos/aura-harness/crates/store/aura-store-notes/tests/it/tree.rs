use crate::support::{note, path, Fixture};
use aura_core_notes::FileKind;
use aura_store_notes::tree::{list, recent, search_contents, walk};

#[test]
fn a_folder_lists_folders_first_then_files_by_name() {
    let fx = Fixture::new();
    fx.put("b.md", "");
    fx.put("A.txt", "");
    fx.put("z/x.md", "");
    fx.put(".hidden.md", "");
    fx.put(".aura-notes-1-1.tmp", "");
    let entries = list(fx.root(), None).unwrap();
    let names: Vec<(&str, bool)> = entries
        .iter()
        .map(|e| (e.path.as_str(), e.folder))
        .collect();
    assert_eq!(names, [("z", true), ("A.txt", false), ("b.md", false)]);
    assert_eq!(entries[2].kind, Some(FileKind::Markdown));
    let inside = list(fx.root(), Some(&path("z"))).unwrap();
    assert_eq!(inside[0].path, path("z/x.md"));
}

#[test]
fn a_walk_finds_every_file() {
    let fx = Fixture::new();
    for p in ["a.md", "x/b.md", "x/y/c.md"] {
        fx.put(p, "");
    }
    let mut found: Vec<String> = walk(fx.root())
        .into_iter()
        .map(|e| e.path.to_string())
        .collect();
    found.sort();
    assert_eq!(found, ["a.md", "x/b.md", "x/y/c.md"]);
}

#[test]
fn recent_lists_the_newest_first() {
    let fx = Fixture::new();
    fx.put("old.md", "");
    fx.put("new.md", "");
    let old = std::fs::File::options()
        .write(true)
        .open(fx.root_dir().join("old.md"))
        .unwrap();
    old.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1))
        .unwrap();
    let got: Vec<_> = recent(&fx.roots, 10).into_iter().map(|(n, _)| n).collect();
    assert_eq!(got, [note("new.md"), note("old.md")]);
    assert_eq!(recent(&fx.roots, 1).len(), 1);
}

#[test]
fn content_search_finds_lines_in_text_notes() {
    let fx = Fixture::new();
    fx.put("a.md", "intro\nthe Budget for 2027\n");
    fx.put("b.txt", "no match");
    fx.put("c.rs", "budget in code is skipped");
    let hits = search_contents(&fx.roots, "budget", 10);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].note, note("a.md"));
    assert_eq!(hits[0].lines[0].line, 1);
}
