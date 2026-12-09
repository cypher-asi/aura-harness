//! What the build and test checks run: the build in one cargo run, the
//! tests under nextest when it is installed.

use super::*;

/// The build check builds the tests too, as `cargo test` will, in the
/// same cargo run: their compile overlaps the libraries' and binaries'.
/// `--lib` only goes with a picked crate that has a library.
#[test]
fn the_build_check_builds_the_tests_too_and_a_library_only_where_there_is_one() {
    let repo = harness();
    repo.merge_entry_changing(&["src/main.rs"]);
    assert_eq!(
        repo.check("build").1,
        ["build --lib --bins --tests --examples -p aura"]
    );

    // A root package of binaries alone: no `--lib`, or cargo fails.
    let repo = binaries_at_the_root();
    repo.merge_entry_changing(&["src/main.rs"]);
    assert_eq!(
        repo.check("build").1,
        ["build --bins --tests --examples -p aura"]
    );
    // With a crate of a library picked too, `--lib` again.
    let repo = binaries_at_the_root();
    repo.merge_entry_changing(&["crates/app/src/lib.rs"]);
    assert_eq!(
        repo.check("build").1,
        ["build --lib --bins --tests --examples -p app -p aura"]
    );
}

/// [`harness`] whose root package, as the real one, has binaries and no
/// library.
fn binaries_at_the_root() -> Repo {
    let repo = harness();
    fs::remove_file(repo.path().join(at("src/lib.rs"))).unwrap();
    repo.write("src/main.rs", "fn main() {}\n");
    repo.write("Cargo.toml", "[package]\nname = \"aura\"\n");
    repo.commit("the root package has no library");
    repo
}

/// What the build check runs for a change to `app`.
const APP_BUILD: &str = "build --lib --bins --tests --examples -p app -p aura";

/// A build failing as stale incremental state in the build cache makes it
/// fail is built once more without that state; any other failure isn't.
#[test]
fn a_build_failing_on_stale_incremental_state_is_built_again_without_it() {
    let repo = harness();
    repo.merge_entry_changing(&["crates/app/src/lib.rs"]);
    let target = repo.path().join(".target");
    let incremental = target.join("debug/incremental/app-1");
    fs::create_dir_all(&incremental).unwrap();
    let fail = repo.path().join(".fail-once");
    fs::write(
        &fail,
        "rust-lld: error: undefined hidden symbol: anon.1.llvm.2\n",
    )
    .unwrap();
    let env = [
        ("QUEUE_CHECK_FAIL_ONCE", fail.to_str().unwrap()),
        ("CARGO_TARGET_DIR", target.to_str().unwrap()),
    ];
    let (ok, calls) = repo.check_with("build", &env);
    assert!(ok, "built again");
    assert_eq!(calls, [APP_BUILD, APP_BUILD]);
    assert!(!incremental.exists(), "its incremental state is gone");

    // A change that doesn't build fails once, as before.
    fs::create_dir_all(&incremental).unwrap();
    fs::write(&fail, "error[E0308]: mismatched types\n").unwrap();
    let (ok, calls) = repo.check_with("build", &env);
    assert!(!ok);
    assert_eq!(calls, [APP_BUILD]);
    assert!(incremental.exists(), "its incremental state is kept");
}

/// On a disk that full, the build cache loses its incremental state, then
/// everything, before anything compiles; with room it keeps all of it.
#[test]
fn a_full_disk_empties_the_build_cache_before_the_build() {
    let repo = harness();
    repo.merge_entry_changing(&["crates/app/src/lib.rs"]);
    let target = repo.path().join(".target");
    let deps = target.join("debug/deps/libapp.rlib");
    let incremental = target.join("debug/incremental/app-1");
    fs::create_dir_all(&incremental).unwrap();
    fs::create_dir_all(deps.parent().unwrap()).unwrap();
    fs::write(&deps, "lib").unwrap();
    let cache = ("CARGO_TARGET_DIR", target.to_str().unwrap());

    let (ok, calls) = repo.check_with("build", &[cache]);
    assert!(ok);
    assert_eq!(calls, [APP_BUILD]);
    assert!(
        incremental.exists() && deps.exists(),
        "room: all of it kept"
    );

    let (ok, calls, said) = repo.check_output("build", &[cache, ("AURA_QUEUE_CACHE_FULL", "0")]);
    assert!(ok);
    assert_eq!(calls, [APP_BUILD]);
    assert!(target.exists() && !deps.exists(), "full: emptied");
    assert!(said.contains("the build cache was deleted"), "{said}");
}

#[test]
fn nextest_runs_the_tests_then_cargo_test_the_doctests() {
    let repo = harness();
    repo.merge_entry_changing(&["crates/ui/src/lib.rs"]);
    let (ok, calls) = repo.check_with("test", &[("QUEUE_CHECK_STUB_NEXTEST", "1")]);
    assert!(ok);
    assert_eq!(
        calls,
        [
            "nextest run --no-tests=pass -p app -p aura -p ui",
            "test --doc -p ui",
        ],
        "only ui keeps doctests"
    );
    // No doctests among the picked crates: no `cargo test --doc`.
    let repo = harness();
    repo.merge_entry_changing(&["crates/app/src/lib.rs"]);
    let (_, calls) = repo.check_with("test", &[("QUEUE_CHECK_STUB_NEXTEST", "1")]);
    assert_eq!(calls, ["nextest run --no-tests=pass -p app -p aura"]);
    // Switched off, or a build: cargo alone.
    let (_, calls) = repo.check_with(
        "test",
        &[
            ("QUEUE_CHECK_STUB_NEXTEST", "1"),
            ("AURA_QUEUE_NEXTEST", "0"),
        ],
    );
    assert_eq!(calls, ["test -p app -p aura"]);
    let (_, calls) = repo.check_with("build", &[("QUEUE_CHECK_STUB_NEXTEST", "1")]);
    assert_eq!(
        calls,
        ["build --lib --bins --tests --examples -p app -p aura"]
    );
}
