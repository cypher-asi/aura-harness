//! The pure parts: deciding, parsing git's output, branch names.

use crate::local_git::observe::{
    clashes, parse_counts, parse_status, parse_worktrees, Observation, Worktree,
};
use crate::local_git::review::valid_branch;
use crate::local_git::sync::{decide, Block, Decision};
use std::path::PathBuf;

fn behind(checkout: Option<&str>) -> Observation {
    Observation {
        target: "main".to_string(),
        local: Some("aaa".to_string()),
        remote: Some("bbb".to_string()),
        behind: 2,
        checkout: checkout.map(PathBuf::from),
        incoming: vec!["src/lib.rs".to_string(), "docs/new/page.md".to_string()],
        ..Observation::default()
    }
}

#[test]
fn decide_follows_origin_only_by_a_safe_fast_forward() {
    let same = Observation {
        remote: Some("aaa".to_string()),
        ..behind(None)
    };
    assert_eq!(decide(&same), Decision::InSync);
    assert_eq!(decide(&behind(None)), Decision::FastForwardRef);
    assert_eq!(
        decide(&behind(Some("/repo"))),
        Decision::FastForwardCheckout(PathBuf::from("/repo"))
    );
    let elsewhere = Observation {
        dirty: vec!["README.md".to_string()],
        ..behind(Some("/repo"))
    };
    assert_eq!(
        decide(&elsewhere),
        Decision::FastForwardCheckout(PathBuf::from("/repo")),
        "edits to other files carry over"
    );
}

#[test]
fn decide_blocks_what_would_clash_or_lose_work() {
    let clash = Observation {
        dirty: vec!["src/lib.rs".to_string()],
        ..behind(Some("/repo"))
    };
    assert!(
        matches!(decide(&clash), Decision::Blocked(Block::Clash { files, .. }) if files == ["src/lib.rs"])
    );
    let untracked_folder = Observation {
        dirty: vec!["docs/new/".to_string()],
        ..behind(Some("/repo"))
    };
    assert!(matches!(
        decide(&untracked_folder),
        Decision::Blocked(Block::Clash { .. })
    ));
    let merging = Observation {
        in_progress: Some("a merge"),
        ..behind(Some("/repo"))
    };
    assert!(matches!(
        decide(&merging),
        Decision::Blocked(Block::InProgress { .. })
    ));
    let ahead = Observation {
        ahead: 1,
        behind: 0,
        ..behind(None)
    };
    assert_eq!(decide(&ahead), Decision::Blocked(Block::Ahead { ahead: 1 }));
    let diverged = Observation {
        ahead: 1,
        ..behind(None)
    };
    assert_eq!(
        decide(&diverged),
        Decision::Blocked(Block::Diverged {
            ahead: 1,
            behind: 2
        })
    );
    let no_origin = Observation {
        remote: None,
        ..behind(None)
    };
    assert!(matches!(decide(&no_origin), Decision::Unavailable(_)));
}

#[test]
fn a_clash_names_the_files_and_says_the_work_is_kept() {
    let files: Vec<String> = (0..7).map(|n| format!("f{n}.rs")).collect();
    let block = Block::Clash {
        files,
        checkout: PathBuf::from("/repo"),
    };
    let said = block.to_string();
    assert!(
        said.contains("f0.rs, f1.rs, f2.rs, f3.rs, f4.rs and 2 more"),
        "{said}"
    );
    assert!(said.contains("/repo"), "{said}");
}

#[test]
fn status_lists_every_path_with_rename_sources() {
    let text = " M src/lib.rs\0R  new.rs\0old.rs\0?? docs/new/\0";
    assert_eq!(
        parse_status(text),
        ["src/lib.rs", "new.rs", "old.rs", "docs/new/"]
    );
    assert!(parse_status("").is_empty());
}

#[test]
fn worktrees_carry_their_branches() {
    let text = "worktree /repo\nHEAD abc\nbranch refs/heads/main\n\n\
                worktree /data/worktrees/x\nHEAD def\nbranch refs/heads/aura/x\n\n\
                worktree /tmp/detached\nHEAD 123\ndetached\n";
    assert_eq!(
        parse_worktrees(text),
        [
            Worktree {
                path: PathBuf::from("/repo"),
                branch: Some("main".to_string())
            },
            Worktree {
                path: PathBuf::from("/data/worktrees/x"),
                branch: Some("aura/x".to_string())
            },
            Worktree {
                path: PathBuf::from("/tmp/detached"),
                branch: None
            },
        ]
    );
}

#[test]
fn counts_and_clashes_read_plainly() {
    assert_eq!(parse_counts("3\t5"), Some((3, 5)));
    assert_eq!(parse_counts("nonsense"), None);
    let incoming = vec!["a.rs".to_string(), "dir/b.rs".to_string()];
    assert_eq!(clashes(&incoming, &["dir/".to_string()]), ["dir/b.rs"]);
    assert!(clashes(&incoming, &["c.rs".to_string()]).is_empty());
}

#[test]
fn only_plain_branch_names_are_taken() {
    for good in ["main", "aura/fix-login-rus220", "release/1.2", "a_b"] {
        assert_eq!(valid_branch(good), Ok(()), "{good}");
    }
    for bad in [
        "",
        "-f",
        "--force",
        "+main",
        "a:b",
        "a..b",
        "a b",
        "a/",
        "/a",
        "a.lock",
        "HEAD",
        "a@{1}",
        "a~1",
        "a/.hidden",
    ] {
        assert!(valid_branch(bad).is_err(), "{bad}");
    }
}
