//! The build check: what it builds, in one cargo run.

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
