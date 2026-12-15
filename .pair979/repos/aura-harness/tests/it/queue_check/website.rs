//! The checks of the aura.ai website in `repos/aura-website`: npm, not
//! cargo. A change there runs `npm ci` and its typecheck, lint and build
//! (the build check) or its tests (the test check), and nothing else;
//! without npm it is skipped with a note, so a runner without Node never
//! holds the queue.

use super::*;

/// What the website's build check runs, through the stub `npm`.
const WEBSITE_BUILD: [&str; 4] = [
    "npm ci --no-audit --no-fund --loglevel=error",
    "npm run typecheck",
    "npm run lint",
    "npm run build",
];
/// What its test check runs.
const WEBSITE_TEST: [&str; 2] = [
    "npm ci --no-audit --no-fund --loglevel=error",
    "npm run test",
];

/// A stub `npm` that records its calls with the stub cargo's, and fails
/// the `npm run` step `QUEUE_CHECK_NPM_FAILS` names.
const STUB_NPM: &str = "#!/bin/sh\n\
echo \"npm $*\" >> \"$CARGO_CALLS\"\n\
[ \"$1\" = run ] && [ \"$2\" = \"$QUEUE_CHECK_NPM_FAILS\" ] && exit 1\n\
exit 0\n";

/// A repo with the website beside the harness and the stub `npm` on the
/// stub `PATH`.
fn harness_beside_website() -> Repo {
    let repo = Repo::new(true);
    repo.write("top:repos/aura-website/package.json", "{}\n");
    repo.commit("website");
    let bin = repo.path().join(".stub-bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join("npm"), STUB_NPM).unwrap();
    make_executable(&bin.join("npm"));
    fs::write(repo.path().join(".git/info/exclude"), ".stub-bin/\n").unwrap();
    repo
}

#[test]
fn a_website_change_runs_only_its_npm_check() {
    let repo = harness_beside_website();
    repo.merge_entry_changing(&["top:repos/aura-website/src/App.tsx"]);
    let (ok, calls) = repo.check("build");
    assert!(ok);
    assert_eq!(
        calls, WEBSITE_BUILD,
        "no cargo: nothing else builds with it"
    );
    let (ok, calls) = repo.check("test");
    assert!(ok);
    assert_eq!(calls, WEBSITE_TEST);
}

#[test]
fn a_failing_website_step_fails_the_entry() {
    let repo = harness_beside_website();
    repo.merge_entry_changing(&["top:repos/aura-website/src/App.tsx"]);
    let (ok, calls) = repo.check_with("build", &[("QUEUE_CHECK_NPM_FAILS", "lint")]);
    assert!(!ok, "a lint failure fails the build check");
    assert_eq!(calls, WEBSITE_BUILD[..3], "the build doesn't run after it");
}

#[test]
fn without_npm_or_the_project_the_website_check_is_skipped() {
    let repo = harness_beside_website();
    repo.merge_entry_changing(&["top:repos/aura-website/src/App.tsx"]);
    let (ok, calls, out) = repo.check_output("test", &[("AURA_QUEUE_NPM", "no-such-npm")]);
    assert!(ok, "{out}");
    assert!(calls.is_empty(), "{calls:?}");
    assert!(out.contains("website: no npm on this machine"), "{out}");

    let repo = Repo::new(true);
    repo.merge_entry_changing(&["top:repos/aura-website/README.md"]);
    let (ok, _, out) = repo.check_output("test", &[]);
    assert!(ok);
    assert!(
        out.contains("no repos/aura-website/package.json yet"),
        "{out}"
    );
}

#[test]
fn the_toolchain_pin_runs_the_website_check_too() {
    let repo = harness_beside_website();
    repo.merge_entry_changing(&["top:rust-toolchain.toml"]);
    let (_, calls) = repo.check("test");
    assert!(
        calls.ends_with(&WEBSITE_TEST.map(String::from)),
        "{calls:?}"
    );
    assert_eq!(calls[0], HARNESS_TEST, "{calls:?}");
}

/// In the queue's jail the checks have no network, so `npm ci` can't run:
/// the website's check is skipped with a note, not failed.
#[test]
fn offline_the_website_check_is_skipped_with_a_note() {
    let repo = harness_beside_website();
    repo.merge_entry_changing(&["top:repos/aura-website/src/App.tsx"]);
    let (ok, calls, out) = repo.check_output("build", &[("AURA_QUEUE_OFFLINE", "1")]);
    assert!(ok, "{out}");
    assert!(calls.is_empty(), "{calls:?}");
    assert!(
        out.contains("queue-check: note: website: the queue's checks run without network"),
        "{out}"
    );
}
