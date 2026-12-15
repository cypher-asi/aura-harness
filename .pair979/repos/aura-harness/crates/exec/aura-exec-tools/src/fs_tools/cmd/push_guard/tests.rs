use super::*;

fn script(text: &str) -> Result<(), ToolError> {
    refuse_raw_push(None, &[], Some(text))
}

fn direct(program: &str, args: &[&str]) -> Result<(), ToolError> {
    let args: Vec<String> = args.iter().map(|a| (*a).to_string()).collect();
    refuse_raw_push(Some(program), &args, None)
}

#[test]
fn every_way_to_type_a_push_is_refused() {
    for text in [
        "git push",
        "git push origin main",
        "git push origin HEAD:main --force",
        "cd repo && git push -u origin aura/x",
        "git -C /work -c user.name=x push",
        "git --git-dir=.git push",
        "/usr/bin/git push",
        "env GIT_TRACE=1 git push",
        "echo hi; git push",
        "sh -c 'git push origin main'",
        "eval \"git push\"",
        "ls | xargs git push",
        "$(git push)",
        "gh pr merge 12 --merge",
        "gh api -X PUT repos/o/r/pulls/12/merge -f merge_method=merge",
        "gh api --method PUT /repos/o/r/pulls/7/merge",
        "gh api -X PATCH repos/o/r/git/refs/heads/main -f sha=abc",
        "gh api repos/o/r/git/refs -f ref=refs/heads/main -f sha=abc",
        "gh api -X POST repos/o/r/merges -f base=main -f head=x",
        "gh api graphql -f query='mutation { mergePullRequest(input: {pullRequestId: \"x\"}) { clientMutationId } }'",
        "gh api graphql -f query='mutation { enablePullRequestAutoMerge(input: {}) { clientMutationId } }'",
        "curl -X PUT -H \"Authorization: token $GH_TOKEN\" https://api.github.com/repos/o/r/pulls/3/merge",
        "curl -X PATCH -H 'Authorization: Bearer t' https://api.github.com/repos/o/r/git/refs/heads/main -d '{}'",
        "curl -H 'Authorization: Bearer t' https://api.github.com/repos/o/r/merges --data '{}'",
        "curl https://api.github.com/graphql -d '{\"query\":\"mutation { mergePullRequest(input:{}) { clientMutationId } }\"}'",
    ] {
        let refused = script(text).expect_err(text);
        assert!(
            refused.to_string().contains("git_ship"),
            "{text}: {refused}"
        );
    }
    assert!(direct("git", &["push", "origin", "main"]).is_err());
    assert!(direct("git", &["-C", "/w", "push"]).is_err());
    assert!(direct("sh", &["-c", "git push origin aura/x"]).is_err());
    assert!(direct("git.exe", &["push"]).is_err());
}

#[test]
fn other_git_and_gh_commands_run() {
    for text in [
        "git status",
        "git fetch origin main",
        "git log --oneline -5",
        "git pull --rebase",
        "git commit -m 'push the button'",
        "git stash push -m wip",
        "gh pr view 12",
        "gh api repos/o/r/pulls/12",
        "gh api repos/o/r/pulls/12/merge-queue-notes",
        "gh api repos/o/r/git/refs/heads/main",
        "gh api repos/o/r/merges",
        "gh api graphql -f query='query { viewer { login } }'",
        "curl -s https://api.github.com/repos/o/r/git/refs/heads/main",
        "curl -X POST https://example.com/git/refs -d x",
        "cargo test -p push-utils",
        "echo pushing",
    ] {
        assert!(script(text).is_ok(), "{text}");
    }
    assert!(
        direct("git", &["-C", "push", "status"]).is_ok(),
        "`push` is -C's value"
    );
    assert!(
        direct("git", &["commit", "-m", "git push later"]).is_err(),
        "text naming a push is refused too"
    );
}

#[test]
fn inherited_config_rewrites_network_push_urls_and_stays_valid() {
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(dir.path())
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", dir.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_ALLOW_PROTOCOL", "")
            .env("LC_ALL", "C")
            .envs(PUSH_BLOCK_ENV)
            .args(args)
            .output()
            .unwrap()
    };
    let ok = |args: &[&str]| {
        let out = git(args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    ok(&["init", "-q"]);
    for prefix in ["https://", "http://", "ssh://", "git@"] {
        let url = format!("{prefix}fixture.invalid/repo");
        ok(&["config", "remote.fixture.url", &url]);
        assert_eq!(ok(&["remote", "get-url", "fixture"]), url);
        assert_eq!(
            ok(&["remote", "get-url", "--push", "fixture"]),
            format!("{BLOCKED_PUSH_URL}fixture.invalid/repo")
        );
    }

    // Every key the guard sets is valid configuration: reading it back
    // through Git's parser succeeds, and push.followTags stays unset.
    assert!(ok(&["config", "--list"]).contains("pushinsteadof=git@"));
    let follow_tags = git(&["config", "--type=bool", "--get", "push.followTags"]);
    assert_eq!(follow_tags.status.code(), Some(1), "unset, not invalid");
}

#[test]
fn a_push_to_a_local_repository_works_under_the_guard() {
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .current_dir(dir.path())
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", dir.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("LC_ALL", "C")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .envs(PUSH_BLOCK_ENV)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "-q", "--bare", "origin.git"]);
    git(&["init", "-q", "-b", "main", "work"]);
    git(&["-C", "work", "commit", "-q", "--allow-empty", "-m", "one"]);
    git(&["-C", "work", "remote", "add", "origin", "../origin.git"]);
    // A test's fixture pushes to a bare repository on disk; the guard
    // only rewrites network URLs, so this must keep working.
    git(&["-C", "work", "push", "-q", "-u", "origin", "main"]);
    git(&[
        "-C",
        "origin.git",
        "rev-parse",
        "--verify",
        "refs/heads/main",
    ]);
}
