//! Two stores added on separate branches, the way
//! `docs/postgres-stores.md` says ("Adding a store"), merge cleanly in
//! either order: the repo's `.gitattributes` merges the lists they touch
//! by union. Runs `git` on copies of the repo's real files.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The lists every store adds lines to, relative to the repo's top.
const CODES: &str = "repos/aura-db/crates/aura-db/src/codes.rs";
const STORES: &str = "repos/aura-harness/crates/store/aura-store-shadow/src/domains/stores/mod.rs";
const TESTS: &str = "repos/aura-harness/crates/store/aura-store-shadow/tests/it/stores/mod.rs";
const DOC: &str = "repos/aura-harness/docs/postgres-stores.md";
const LISTS: [&str; 4] = [CODES, STORES, TESTS, DOC];

/// The repo's top: this crate is `repos/aura-harness/crates/store/<crate>`.
fn repo_top() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(5)
        .expect("the repo's top")
        .to_path_buf()
}

fn git(dir: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git runs");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

fn ok(dir: &Path, args: &[&str]) -> String {
    let (done, text) = git(dir, args);
    assert!(done, "git {args:?}: {text}");
    text
}

fn read(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap()
}

fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// `text` with `line` inserted before the first line that is `before`
/// once trimmed: where a store's line goes, at the end of its list.
fn insert_before(text: &str, before: &str, line: &str) -> String {
    let at = text
        .lines()
        .position(|l| l.trim() == before)
        .unwrap_or_else(|| panic!("no `{before}` line"));
    let mut lines: Vec<&str> = text.lines().collect();
    lines.insert(at, line);
    lines.join("\n") + "\n"
}

/// A repo with the real `.gitattributes` and lists, on `main`.
fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let top = repo_top();
    ok(dir.path(), &["init", "-q", "-b", "main"]);
    for (key, value) in [("user.name", "t"), ("user.email", "t@t")] {
        ok(dir.path(), &["config", key, value]);
    }
    write(dir.path(), ".gitattributes", &read(&top, ".gitattributes"));
    for list in LISTS {
        write(dir.path(), list, &read(&top, list));
    }
    ok(dir.path(), &["add", "-A"]);
    ok(dir.path(), &["commit", "-q", "-m", "main"]);
    dir
}

/// Add store `name` with code `code` on a new branch off `main`, as the
/// doc says: its own module, then its lines in each list.
fn add_store(dir: &Path, name: &str, code: i16) {
    ok(dir, &["checkout", "-q", "-b", name, "main"]);
    let module =
        format!("repos/aura-harness/crates/store/aura-store-shadow/src/domains/stores/{name}.rs");
    write(dir, &module, &format!("//! The {name} store.\n"));
    let codes = insert_before(
        &read(dir, CODES),
        "];",
        &format!("    ({code}, \"{name}\"),"),
    );
    write(dir, CODES, &codes);
    let stores = insert_before(
        &read(dir, STORES),
        "/// Every store, in no particular order.",
        &format!("// {code}: {name}\npub mod {name};\n"),
    );
    let stores = insert_before(&stores, "];", &format!("    &{name}::STORE,"));
    write(dir, STORES, &stores);
    write(
        dir,
        TESTS,
        &(read(dir, TESTS) + &format!("// {name}\nmod {name};\n")),
    );
    let doc =
        read(dir, DOC) + &format!("\n- **{name}** ({code}: `{name}`). Copied and verified.\n");
    write(dir, DOC, &doc);
    ok(dir, &["add", "-A"]);
    ok(dir, &["commit", "-q", "-m", name]);
}

/// Every line both stores added, in `dir`'s working tree.
fn assert_both_stores(dir: &Path) {
    for name in ["alpha", "beta"] {
        assert!(
            read(dir, CODES).contains(&format!("\"{name}\"),")),
            "{name}"
        );
        let stores = read(dir, STORES);
        assert!(stores.contains(&format!("pub mod {name};")), "{name}");
        assert!(stores.contains(&format!("&{name}::STORE,")), "{name}");
        assert!(read(dir, TESTS).contains(&format!("mod {name};")), "{name}");
        assert!(read(dir, DOC).contains(&format!("**{name}**")), "{name}");
    }
}

#[test]
fn two_stores_added_in_parallel_merge_in_either_order() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!("skipped: no git");
        return;
    }
    let dir = repo();
    add_store(dir.path(), "alpha", 90);
    add_store(dir.path(), "beta", 91);
    for (first, second) in [("alpha", "beta"), ("beta", "alpha")] {
        let landed = format!("{first}-then-{second}");
        ok(dir.path(), &["checkout", "-q", "-b", &landed, "main"]);
        ok(dir.path(), &["merge", "-q", "--no-edit", first]);
        let (clean, said) = git(dir.path(), &["merge", "--no-edit", second]);
        assert!(clean, "{first} then {second} conflicted: {said}");
        assert!(ok(dir.path(), &["status", "--porcelain"]).trim().is_empty());
        assert_both_stores(dir.path());
    }
}

#[test]
fn every_list_a_store_adds_to_is_merged_by_union() {
    let attributes = read(&repo_top(), ".gitattributes");
    for list in LISTS {
        assert!(
            attributes
                .lines()
                .any(|line| line.trim() == format!("{list} merge=union")),
            "{list} is not marked merge=union in .gitattributes"
        );
    }
}
