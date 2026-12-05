//! The queue settling conflicts with real git: a CHANGELOG-only conflict
//! and a Cargo.lock conflict are resolved and land; a real code conflict
//! goes back with its files listed.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use aura_exec_merge_queue::{
    GitIntegrator, Limits, MergeEntry, MergeQueue, MergeRequest, MergeStatus, Origin, Processor,
    QueueConfig, QueuedPush, RepoPaths,
};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

const CHANGELOG: &str = "# Changelog\n\n## [Unreleased]\n\n### Old\n\n- old\n";

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn commit_all(dir: &Path, message: &str) -> String {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", message]);
    git(dir, &["rev-parse", "HEAD"])
}

/// A bare origin whose `main` has `files`, the hub's clone and an
/// agent's clone.
struct World {
    _root: tempfile::TempDir,
    origin: PathBuf,
    hub: PathBuf,
    agent: PathBuf,
}

fn world(files: &[(&str, &str)]) -> World {
    let root = tempfile::tempdir().unwrap();
    let origin = root.path().join("origin.git");
    let seed = root.path().join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    let bare = origin.to_str().unwrap();
    git(root.path(), &["init", "-q", "--bare", "-b", "main", bare]);
    git(&seed, &["init", "-q", "-b", "main"]);
    for (file, text) in files {
        write(&seed, file, text);
    }
    commit_all(&seed, "seed");
    git(&seed, &["remote", "add", "origin", bare]);
    git(&seed, &["push", "-q", "origin", "main"]);
    let hub = root.path().join("hub");
    let agent = root.path().join("agent");
    for clone in [&hub, &agent] {
        git(root.path(), &["clone", "-q", bare, clone.to_str().unwrap()]);
    }
    World {
        _root: root,
        origin,
        hub,
        agent,
    }
}

/// The agent branches `branch` off origin's main, writes `files`, commits
/// and pushes; the push to queue.
fn agent_pushes(world: &World, branch: &str, files: &[(&str, &str)]) -> MergeRequest {
    git(&world.agent, &["fetch", "-q", "origin"]);
    git(
        &world.agent,
        &["checkout", "-q", "-B", branch, "origin/main"],
    );
    for (file, text) in files {
        write(&world.agent, file, text);
    }
    let head = commit_all(&world.agent, branch);
    git(&world.agent, &["push", "-q", "origin", branch]);
    MergeRequest {
        push: QueuedPush {
            branch: branch.to_string(),
            head,
            remote: Some("origin".to_string()),
        },
        origin: Origin::default(),
    }
}

async fn queue(world: &World, config: QueueConfig) -> (MergeQueue, Processor) {
    let repo = RepoPaths::of(&world.hub).await.unwrap();
    let integrator = Arc::new(GitIntegrator::new(repo.clone(), config));
    let queue = MergeQueue::open(repo, integrator, Limits::default())
        .await
        .unwrap();
    let processor = queue.processor().await.unwrap().unwrap();
    (queue, processor)
}

/// Queue both requests, made off the same main, and run them in turn;
/// returns the second, finished.
async fn land_both(
    queue: &MergeQueue,
    processor: &Processor,
    first: MergeRequest,
    second: MergeRequest,
) -> MergeEntry {
    queue.enqueue(first).await.unwrap();
    queue.enqueue(second).await.unwrap();
    let first = processor.process_next().await.unwrap().unwrap();
    assert_eq!(first.status, MergeStatus::Merged, "{:?}", first.detail);
    processor.process_next().await.unwrap().unwrap()
}

fn on_main(world: &World, file: &str) -> String {
    git(&world.origin, &["show", &format!("main:{file}")])
}

fn has(program: &str) -> bool {
    Command::new(program).arg("--version").output().is_ok()
}

fn with_entry(title: &str) -> String {
    CHANGELOG.replace(
        "## [Unreleased]\n\n",
        &format!("## [Unreleased]\n\n### {title}\n\n- {title}\n\n"),
    )
}

#[tokio::test]
async fn a_changelog_only_conflict_is_resolved_and_lands_checked() {
    if !has("git") {
        return;
    }
    let world = world(&[("CHANGELOG.md", CHANGELOG), ("README", "hello\n")]);
    // The check fails on any conflict marker, so it proves the checks ran
    // on the resolved commit.
    let config = QueueConfig {
        build: Some("! grep -q '<<<<<<<' CHANGELOG.md".to_string()),
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    let first = agent_pushes(
        &world,
        "aura/a",
        &[("CHANGELOG.md", &with_entry("A")), ("a.rs", "a\n")],
    );
    let second = agent_pushes(
        &world,
        "aura/b",
        &[("CHANGELOG.md", &with_entry("B")), ("b.rs", "b\n")],
    );
    let done = land_both(&queue, &processor, first, second).await;
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    let detail = done.detail.unwrap_or_default();
    assert!(
        detail.contains("resolved CHANGELOG.md mechanically") && detail.contains("build passed"),
        "{detail}"
    );
    let changelog = on_main(&world, "CHANGELOG.md");
    assert!(
        changelog.contains("### A") && changelog.contains("### B") && changelog.contains("### Old"),
        "{changelog}"
    );
    assert!(!changelog.contains("<<<<<<<"), "{changelog}");
    let files = git(&world.origin, &["ls-tree", "--name-only", "main"]);
    assert!(files.contains("a.rs") && files.contains("b.rs"), "{files}");
}

#[tokio::test]
async fn a_code_conflict_goes_back_with_its_files_listed() {
    if !has("git") {
        return;
    }
    let world = world(&[("CHANGELOG.md", CHANGELOG), ("src/lib.rs", "fn a() {}\n")]);
    let (queue, processor) = queue(&world, QueueConfig::unchecked("main")).await;
    let first = agent_pushes(
        &world,
        "aura/a",
        &[
            ("CHANGELOG.md", &with_entry("A")),
            ("src/lib.rs", "fn a() { 1 }\n"),
        ],
    );
    let second = agent_pushes(
        &world,
        "aura/b",
        &[
            ("CHANGELOG.md", &with_entry("B")),
            ("src/lib.rs", "fn a() { 2 }\n"),
        ],
    );
    let done = land_both(&queue, &processor, first, second).await;
    assert_eq!(done.status, MergeStatus::Failed);
    let detail = done.detail.unwrap_or_default();
    assert!(detail.contains("in src/lib.rs;"), "{detail}");
    assert!(
        detail.contains("CHANGELOG.md conflicted too"),
        "the generated file is named apart: {detail}"
    );
    assert!(!detail.contains("in CHANGELOG.md"), "{detail}");
    assert_eq!(
        on_main(&world, "src/lib.rs"),
        "fn a() { 1 }",
        "main keeps the first entry only"
    );

    // The aborted merge leaves the worktree ready for the next entry.
    let next = agent_pushes(&world, "aura/c", &[("c.rs", "c\n")]);
    queue.enqueue(next).await.unwrap();
    let next = processor.process_next().await.unwrap().unwrap();
    assert_eq!(next.status, MergeStatus::Merged, "{:?}", next.detail);
}

/// Names long enough that rustfmt packs their list into several lines.
const NAMES: [&str; 12] = [
    "AgentsTab",
    "ArchiveRow",
    "ChannelGroup",
    "ContextIndicator",
    "ContextShare",
    "FoldControl",
    "HostedWorkflow",
    "LastSelection",
    "PaneChrome",
    "ProseMeasure",
    "SettingsArea",
    "WorkspaceTarget",
];

/// A crate root re-exporting `names` as rustfmt formats it, then `body`.
fn packed(names: &[&str], body: &str) -> String {
    let source = format!(
        "pub use app::{{{}}};\n\nmod app {{}}\n{body}",
        names.join(", ")
    );
    let mut rustfmt = Command::new("rustfmt")
        .args(["--emit", "stdout", "--edition", "2021"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut rustfmt.stdin.take().unwrap(), source.as_bytes()).unwrap();
    let out = rustfmt.wait_with_output().unwrap();
    assert!(out.status.success(), "rustfmt: {source}");
    String::from_utf8(out.stdout).unwrap()
}

fn names_with(drop: &str, add: &str) -> Vec<&'static str> {
    let mut names: Vec<&str> = NAMES.iter().copied().filter(|name| *name != drop).collect();
    if let Some(&name) = ["ClickCounter", "SwarmView"]
        .iter()
        .find(|name| **name == add)
    {
        names.push(name);
        names.sort_unstable();
    }
    names
}

#[tokio::test]
async fn names_two_entries_add_to_one_packed_use_list_both_land() {
    if !has("git") || !has("rustfmt") {
        return;
    }
    let seed = packed(&NAMES, "");
    let world = world(&[("src/lib.rs", &seed)]);
    let config = QueueConfig {
        build: Some("rustfmt --check --edition 2021 src/lib.rs".to_string()),
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    let ours = packed(&names_with("", "SwarmView"), "");
    let theirs = packed(&names_with("ContextShare", "ClickCounter"), "");
    let first = agent_pushes(&world, "aura/a", &[("src/lib.rs", &ours)]);
    let second = agent_pushes(&world, "aura/b", &[("src/lib.rs", &theirs)]);
    let done = land_both(&queue, &processor, first, second).await;
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    let detail = done.detail.unwrap_or_default();
    assert!(
        detail.contains("resolved src/lib.rs mechanically") && detail.contains("build passed"),
        "{detail}"
    );
    let mut both = names_with("ContextShare", "ClickCounter");
    both.push("SwarmView");
    both.sort_unstable();
    assert_eq!(on_main(&world, "src/lib.rs"), packed(&both, "").trim_end());
}

#[tokio::test]
async fn a_code_conflict_beside_a_use_list_goes_back() {
    if !has("git") || !has("rustfmt") {
        return;
    }
    let seed = packed(&NAMES, "\nfn f() {}\n");
    let world = world(&[("src/lib.rs", &seed)]);
    let (queue, processor) = queue(&world, QueueConfig::unchecked("main")).await;
    let ours = packed(&names_with("", "SwarmView"), "\nfn f() { 1 }\n");
    let theirs = packed(
        &names_with("ContextShare", "ClickCounter"),
        "\nfn f() { 2 }\n",
    );
    let first = agent_pushes(&world, "aura/a", &[("src/lib.rs", &ours)]);
    let second = agent_pushes(&world, "aura/b", &[("src/lib.rs", &theirs)]);
    let done = land_both(&queue, &processor, first, second).await;
    assert_eq!(done.status, MergeStatus::Failed);
    let detail = done.detail.unwrap_or_default();
    assert!(detail.contains("in src/lib.rs;"), "{detail}");
}

/// A crate with room for a dependency of `a` and one of `b` far enough
/// apart in its manifest that they merge cleanly.
const MANIFEST: &str = "[package]\nname = \"t\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
[dependencies]\n# a's\n\n# -\n# -\n# -\n# -\n\n[dev-dependencies]\n# b's\n";

fn with_dependency(after: &str, name: &str) -> String {
    MANIFEST.replace(after, &format!("{after}\n{name} = {{ path = \"{name}\" }}"))
}

fn path_crate(name: &str) -> [(String, String); 2] {
    [
        (
            format!("{name}/Cargo.toml"),
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
        ),
        (format!("{name}/src/lib.rs"), String::new()),
    ]
}

/// The agent's push adding path dependency `name` after `after`, with
/// the lockfile cargo writes for it.
fn adds_dependency(world: &World, branch: &str, after: &str, name: &str) -> MergeRequest {
    git(&world.agent, &["fetch", "-q", "origin"]);
    git(
        &world.agent,
        &["checkout", "-q", "-B", branch, "origin/main"],
    );
    write(&world.agent, "Cargo.toml", &with_dependency(after, name));
    for (file, text) in path_crate(name) {
        write(&world.agent, &file, &text);
    }
    lock(&world.agent);
    let head = commit_all(&world.agent, branch);
    git(&world.agent, &["push", "-q", "origin", branch]);
    MergeRequest {
        push: QueuedPush {
            branch: branch.to_string(),
            head,
            remote: Some("origin".to_string()),
        },
        origin: Origin::default(),
    }
}

fn lock(dir: &Path) {
    let out = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--offline"])
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[tokio::test]
async fn a_cargo_lock_conflict_is_regenerated_from_the_merged_manifest() {
    if !has("git") || !has("cargo") {
        return;
    }
    let seed = tempfile::tempdir().unwrap();
    write(seed.path(), "Cargo.toml", MANIFEST);
    write(seed.path(), "src/lib.rs", "");
    lock(seed.path());
    let seeded_lock = std::fs::read_to_string(seed.path().join("Cargo.lock")).unwrap();
    let world = world(&[
        ("Cargo.toml", MANIFEST),
        ("src/lib.rs", ""),
        ("Cargo.lock", &seeded_lock),
    ]);
    let (queue, processor) = queue(&world, QueueConfig::unchecked("main")).await;
    let first = adds_dependency(&world, "aura/a", "# a's", "dep_a");
    let second = adds_dependency(&world, "aura/b", "# b's", "dep_b");
    let done = land_both(&queue, &processor, first, second).await;
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    let detail = done.detail.unwrap_or_default();
    assert!(
        detail.contains("resolved Cargo.lock mechanically"),
        "{detail}"
    );
    let lockfile = on_main(&world, "Cargo.lock");
    assert!(
        lockfile.contains("name = \"dep_a\"") && lockfile.contains("name = \"dep_b\""),
        "{lockfile}"
    );
    assert!(!lockfile.contains("<<<<<<<"), "{lockfile}");
}

/// An entry made before main moved its `crates/` under `repos/h/` adds a
/// file in a folder that is new on it and edits the file beside that
/// folder, as #278 did across the `repos/` move: the queue lands the new
/// file in the moved folder, where the edit went, and the build that
/// needs the two together passes.
#[tokio::test]
async fn a_file_added_under_a_folder_main_moved_from_the_top_lands_in_its_new_place() {
    if !has("git") {
        return;
    }
    let world = world(&[("crates/q/src/link.rs", "a\n"), ("README", "hello\n")]);
    let config = QueueConfig {
        build: Some(
            "test -f repos/h/crates/q/src/link/pause.rs && ! test -e crates \
             && grep -q pause repos/h/crates/q/src/link.rs"
                .to_string(),
        ),
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    let entry = agent_pushes(
        &world,
        "aura/pause",
        &[
            ("crates/q/src/link/pause.rs", "p\n"),
            ("crates/q/src/link.rs", "a\nmod pause;\n"),
        ],
    );
    // main moves the folder after the entry branched off.
    git(
        &world.agent,
        &["checkout", "-q", "-B", "mover", "origin/main"],
    );
    std::fs::create_dir_all(world.agent.join("repos/h")).unwrap();
    git(&world.agent, &["mv", "crates", "repos/h/crates"]);
    git(&world.agent, &["commit", "-qm", "move"]);
    git(&world.agent, &["push", "-q", "origin", "mover:main"]);

    queue.enqueue(entry).await.unwrap();
    let done = processor.process_next().await.unwrap().unwrap();
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    let detail = done.detail.unwrap_or_default();
    assert!(detail.contains("moved 1 file(s)"), "{detail}");
    assert_eq!(on_main(&world, "repos/h/crates/q/src/link/pause.rs"), "p");
    let files = git(&world.origin, &["ls-tree", "-r", "--name-only", "main"]);
    assert!(
        !files.contains("\ncrates/") && !files.starts_with("crates/"),
        "{files}"
    );
}
