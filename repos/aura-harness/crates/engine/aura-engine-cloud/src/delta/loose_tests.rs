use super::*;
use crate::test_git::{command, git as sh};

fn out(dir: &Path, args: &[&str]) -> String {
    let output = command()
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git");
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn commit(dir: &Path, file: &str, text: &str) -> String {
    let path = dir.join(file);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    std::fs::write(path, text).expect("write");
    sh(dir, &["add", "-A"]);
    sh(dir, &["commit", "-q", "-m", text]);
    out(dir, &["rev-parse", "HEAD"])
}

/// The bytes of the loose object file of `id` in the repo at `dir`.
fn object_file(dir: &Path, id: &str) -> Vec<u8> {
    let (fan, rest) = id.split_at(2);
    std::fs::read(dir.join(".git/objects").join(fan).join(rest)).expect("a loose object")
}

/// The project with one commit, and a clone of it (the machine) with a
/// second commit that adds a file in a folder. Returns the temp dir, the
/// project, the machine and the machine's new commit.
fn machine_ahead() -> (
    tempfile::TempDir,
    std::path::PathBuf,
    std::path::PathBuf,
    String,
) {
    let root = tempfile::tempdir().expect("tempdir");
    let project = root.path().join("project");
    std::fs::create_dir(&project).expect("mkdir");
    sh(&project, &["init", "-q"]);
    commit(&project, "a.rs", "seeded");
    let machine = root.path().join("machine");
    let (from, to) = (project.display().to_string(), machine.display().to_string());
    sh(root.path(), &["clone", "-q", &from, &to]);
    let head = commit(&machine, "src/new.rs", "the member's commit");
    (root, project, machine, head)
}

/// Take `id` and all it reaches from `machine`'s loose object files into
/// `scratch`; how many objects were read.
fn take(scratch: &Scratch, machine: &Path, id: &str) -> usize {
    let mut wanted = scratch.missing(&[id.to_string()]).expect("missing");
    let mut read = 0;
    while let Some(id) = wanted.pop() {
        let (kind, body) = inflate(&object_file(machine, &id), 1 << 20).expect("inflate");
        let named = children(kind, &body, id.len()).expect("children");
        scratch.store(&id, kind, &body).expect("store");
        read += 1;
        wanted.extend(scratch.missing(&named).expect("missing"));
    }
    read
}

#[test]
fn a_commit_is_rebuilt_from_its_loose_objects_and_fetched_as_the_same_commit() {
    let (_root, project, machine, head) = machine_ahead();
    let scratch = Scratch::beside(&project).expect("scratch");
    // The commit, the root tree, `src`'s tree and the new file: the
    // seeded file is the project's already.
    assert_eq!(take(&scratch, &machine, &head), 4);
    scratch.point("aura/fix-rus1", &head).expect("whole");
    crate::delta::fetch_shipped(&project, scratch.path(), "aura/fix-rus1", &head)
        .expect("fetched from the scratch repo");
    assert!(crate::delta::has_commit(&project, &head));
    assert_eq!(
        out(&project, &["show", &format!("{head}:src/new.rs")]),
        "the member's commit"
    );
    assert_eq!(
        scratch.missing(&[head]).expect("missing"),
        Vec::<String>::new()
    );
}

#[test]
fn an_object_that_is_not_what_its_id_says_is_refused() {
    let (_root, project, machine, head) = machine_ahead();
    let scratch = Scratch::beside(&project).expect("scratch");
    let blob = out(&machine, &["rev-parse", &format!("{head}:src/new.rs")]);
    let (kind, body) = inflate(&object_file(&machine, &blob), 1 << 20).expect("inflate");
    assert_eq!(kind, ObjectKind::Blob);
    // The right bytes under another id, and other bytes under the id.
    let other = "0123456789abcdef0123456789abcdef01234567";
    assert!(scratch.store(other, kind, &body).is_err());
    assert!(scratch.store(&blob, kind, b"something else").is_err());
    assert!(scratch.store(&blob, ObjectKind::Commit, &body).is_err());
    scratch
        .store(&blob, kind, &body)
        .expect("the object itself");
    // A branch whose objects are not all here can't be pointed at.
    let err = scratch
        .point("aura/fix-rus1", &head)
        .expect_err("not whole");
    assert!(err.to_string().contains("not whole"), "{err}");
    assert!(scratch.point("aura/../x", &head).is_err());
    assert!(scratch.missing(&["HEAD".to_string()]).is_err());
}

#[test]
fn only_bounded_commits_trees_and_files_inflate() {
    let (_root, _project, machine, head) = machine_ahead();
    let raw = object_file(&machine, &head);
    let (kind, body) = inflate(&raw, 1 << 20).expect("inflate");
    assert_eq!(kind, ObjectKind::Commit);
    let named = children(kind, &body, head.len()).expect("children");
    assert_eq!(named.len(), 2, "its tree and its parent: {named:?}");
    assert_eq!(
        inflate(&raw, 8).unwrap_err(),
        "larger than an object read from a machine may be"
    );
    assert!(inflate(b"not zlib", 1 << 20).is_err());
    assert!(inflate(&raw[..raw.len() / 2], 1 << 20).is_err());
    // A tag is none of the three kinds a branch is made of.
    sh(&machine, &["tag", "-a", "v1", "-m", "tagged"]);
    let tag = out(&machine, &["rev-parse", "v1"]);
    assert_eq!(
        inflate(&object_file(&machine, &tag), 1 << 20).unwrap_err(),
        "neither a commit, a tree nor a file"
    );
}

#[test]
fn a_tree_names_its_entries_but_a_submodules_commit() {
    let id = [0xabu8; 20];
    let mut tree = Vec::new();
    for (mode, name) in [("100644", "a.rs"), ("160000", "vendored"), ("40000", "src")] {
        tree.extend_from_slice(format!("{mode} {name}\0").as_bytes());
        tree.extend_from_slice(&id);
    }
    let named = children(ObjectKind::Tree, &tree, 40).expect("entries");
    assert_eq!(named, vec!["ab".repeat(20); 2]);
    assert!(children(ObjectKind::Tree, &tree[..tree.len() - 3], 40).is_err());
    assert!(children(ObjectKind::Tree, b"100644 no-nul", 40).is_err());
    assert!(children(ObjectKind::Commit, b"tree zz\n\nmessage", 40).is_err());
    assert!(children(ObjectKind::Commit, b"\nno tree", 40).is_err());
    assert_eq!(children(ObjectKind::Blob, b"tree x", 40), Ok(Vec::new()));
}

/// Take `id` and what it reaches into `scratch` as [`take`] does, but
/// the object `left`.
fn take_but(scratch: &Scratch, machine: &Path, id: &str, left: &str) {
    let mut wanted = scratch.missing(&[id.to_string()]).expect("missing");
    while let Some(id) = wanted.pop().filter(|id| id != left) {
        let (kind, body) = inflate(&object_file(machine, &id), 1 << 20).expect("inflate");
        let named = children(kind, &body, id.len()).expect("children");
        scratch.store(&id, kind, &body).expect("store");
        wanted.extend(scratch.missing(&named).expect("missing"));
    }
}

#[test]
fn a_machines_working_tree_is_carried_into_the_project_without_what_was_left_out() {
    const MEMBER: &str = "ab12";
    let (_root, project, machine, head) = machine_ahead();
    std::fs::write(machine.join("notes.md"), "uncommitted").expect("write");
    std::fs::write(machine.join("a big one.bin"), "too large to read").expect("write");
    sh(&machine, &["add", "-A"]);
    let tree = out(&machine, &["write-tree"]);
    let big = out(&machine, &["rev-parse", &format!("{tree}:a big one.bin")]);
    let scratch = Scratch::beside(&project).expect("scratch");
    take(&scratch, &machine, &head);
    take_but(&scratch, &machine, &tree, &big);
    let kept = format!("{}/{MEMBER}", crate::delta::CARRIED_REFS);
    let fetch = || crate::delta::fetch_carried(&project, scratch.path(), CARRIER_REF, MEMBER);

    // A tree with a file that was not read can't reach the project.
    scratch.carry(&head, &tree).expect("committed");
    assert!(fetch().is_err(), "an object is missing");

    let none = HashSet::new();
    assert_eq!(
        scratch.without(&tree, &none).expect("whole"),
        (tree.clone(), Vec::new())
    );
    let (smaller, paths) = scratch
        .without(&tree, &HashSet::from([big]))
        .expect("rewritten");
    assert_eq!(paths, ["a big one.bin"]);
    scratch.carry(&head, &smaller).expect("committed");
    fetch().expect("fetched");
    assert_eq!(out(&project, &["rev-parse", &format!("{kept}^")]), head);
    assert_eq!(
        out(&project, &["rev-parse", &format!("{kept}^{{tree}}")]),
        smaller
    );
    assert_eq!(
        out(&project, &["ls-tree", "-r", "--name-only", &kept]),
        "a.rs\nnotes.md\nsrc/new.rs"
    );
    assert_eq!(out(&project, &["status", "--porcelain"]), "");
    assert_eq!(out(&project, &["branch", "--list"]), "* main");

    crate::delta::drop_carried(&project, MEMBER).expect("dropped");
    assert_eq!(
        out(&project, &["for-each-ref", crate::delta::CARRIED_REFS]),
        ""
    );
    for (source_ref, member) in [("refs/tags/v1", MEMBER), (CARRIER_REF, "../x")] {
        let refused = crate::delta::fetch_carried(&project, scratch.path(), source_ref, member);
        assert!(refused.is_err(), "{source_ref} for {member}");
    }
    assert!(scratch.carry("HEAD", &smaller).is_err());
}

#[test]
fn the_start_of_an_object_file_says_what_it_is_and_how_large() {
    let (_root, _project, machine, head) = machine_ahead();
    let body = "x".repeat(200_000);
    std::fs::write(machine.join("large.txt"), &body).expect("write");
    let blob = out(&machine, &["hash-object", "-w", "large.txt"]);
    let raw = object_file(&machine, &blob);
    assert_eq!(peek(&raw), Some((ObjectKind::Blob, 200_000)));
    assert_eq!(
        peek(&raw[..raw.len().min(24)]),
        Some((ObjectKind::Blob, 200_000)),
        "a file's first part is enough"
    );
    let commit = object_file(&machine, &head);
    assert!(matches!(peek(&commit), Some((ObjectKind::Commit, _))));
    assert_eq!(peek(b"not zlib"), None);
    assert_eq!(peek(&[]), None);
}
