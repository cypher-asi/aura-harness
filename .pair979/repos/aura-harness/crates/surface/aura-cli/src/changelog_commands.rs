//! `aura changelog`: assemble a project's fragments into its changelog,
//! newest first, for a release: the harness's
//! `repos/aura-harness/changelog.d/` into its CHANGELOG.md, or with
//! `--project gateway` (or `aura-db`) that project's, in its own folder
//! under `repos/`. A release writes one
//! project's changelog only.
//!
//! A fragment's age is when git added it (`git log --diff-filter=A`); one
//! not committed yet counts as newest. Without `--write` nothing changes:
//! the entries that would go under `[Unreleased]` are printed. Every mode
//! first checks that no fragment's entry is already in its changelog;
//! `--check` does only that, and without `--project` for every project
//! that keeps fragments.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Context as _;
use aura_exec_merge_queue::changelog::{
    assemble, check, newest_first, paths_in, section, Fragment, Project, PROJECTS,
};

use crate::cli::ChangelogArgs;

/// Run `aura changelog`.
///
/// # Errors
/// The folder is not in a git repo, or the fragments or CHANGELOG.md
/// can't be read, assembled or written.
pub async fn cmd_changelog(args: ChangelogArgs) -> anyhow::Result<()> {
    tokio::task::spawn_blocking(move || run(&args))
        .await
        .context("the changelog task stopped")?
}

fn run(args: &ChangelogArgs) -> anyhow::Result<()> {
    let start = args.repo.clone().unwrap_or_else(|| PathBuf::from("."));
    let top = repo_top(&start)?;
    let named = args.project.as_deref().and_then(Project::named);
    if args.check && named.is_none() {
        // Every project with a fragment folder; the harness's even when
        // it has none, as before projects.
        for project in PROJECTS {
            if project == Project::HARNESS || top.join(project.fragment_dir).is_dir() {
                check_project(&top, project)?;
            }
        }
        return Ok(());
    }
    let project = named.unwrap_or(Project::HARNESS);
    if args.check {
        return check_project(&top, project);
    }
    let (dir, path, changelog, fragments) = read_project(&top, project)?;
    if fragments.is_empty() {
        println!("No changelog fragments in {}.", dir.display());
        return Ok(());
    }
    let fragments = newest_first(fragments, &added_times(&top, project));
    if !args.write {
        println!("{}", section(&fragments)?);
        return Ok(());
    }
    let assembled = assemble(&changelog, &fragments)?;
    std::fs::write(&path, assembled).with_context(|| format!("writing {}", path.display()))?;
    for fragment in paths_in(&dir, &fragments) {
        std::fs::remove_file(&fragment)
            .with_context(|| format!("deleting {}", fragment.display()))?;
    }
    println!(
        "Put {} fragments into {}; commit it with the deleted fragments.",
        fragments.len(),
        path.display()
    );
    Ok(())
}

/// `project`'s fragment folder, changelog path, changelog text and
/// fragments, checked: every mode checks first, as a duplicate would be
/// listed twice.
fn read_project(
    top: &Path,
    project: Project,
) -> anyhow::Result<(PathBuf, PathBuf, String, Vec<Fragment>)> {
    let dir = top.join(project.fragment_dir);
    let fragments = Fragment::read_dir(&dir)?;
    let path = top.join(project.changelog);
    let changelog =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    check(&changelog, &fragments).with_context(|| format!("the {} changelog", project.name))?;
    Ok((dir, path, changelog, fragments))
}

/// `--check` for one project.
fn check_project(top: &Path, project: Project) -> anyhow::Result<()> {
    let (dir, path, _, fragments) = read_project(top, project)?;
    println!(
        "{} changelog fragments in {}; none is already in {}.",
        fragments.len(),
        dir.display(),
        path.display()
    );
    Ok(())
}

/// The top of the repo `dir` is in.
fn repo_top(dir: &Path) -> anyhow::Result<PathBuf> {
    let out = git(dir, &["rev-parse", "--show-toplevel"])?;
    Ok(PathBuf::from(out.trim()))
}

/// When git added each of `project`'s fragments, by file name; the
/// latest add wins. Empty when git can't tell (the order is by name then).
fn added_times(top: &Path, project: Project) -> HashMap<String, i64> {
    let args = [
        "log",
        "--diff-filter=A",
        "--format=%x00%ct",
        "--name-only",
        "--",
        project.fragment_dir,
    ];
    git(top, &args).map_or_else(|_| HashMap::new(), |log| parse_added(&log))
}

/// `git log --format=%x00%ct --name-only` output as file name to time,
/// keeping the first (newest) time each name appears with.
fn parse_added(log: &str) -> HashMap<String, i64> {
    let mut added = HashMap::new();
    let mut time = None;
    for line in log.lines() {
        if let Some(stamp) = line.strip_prefix('\0') {
            time = stamp.trim().parse::<i64>().ok();
        } else if let (Some(at), Some(name)) = (time, Path::new(line.trim()).file_name()) {
            added
                .entry(name.to_string_lossy().into_owned())
                .or_insert(at);
        }
    }
    added
}

fn git(dir: &Path, args: &[&str]) -> anyhow::Result<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .with_context(|| format!("running git {}", args.join(" ")))?;
    anyhow::ensure!(
        out.status.success(),
        "git {} in {}: {}",
        args.first().copied().unwrap_or_default(),
        dir.display(),
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A git repo with the harness's and the gateway's changelogs, each
    /// with one fragment, the gateway's `### Gateway entry`.
    fn two_projects() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path();
        let git = |args: &[&str]| {
            let ok = Command::new("git")
                .args(args)
                .current_dir(top)
                .status()
                .unwrap();
            assert!(ok.success(), "git {args:?}");
        };
        git(&["init", "-q"]);
        for (changelog, fragment, title) in [
            (
                "repos/aura-harness/CHANGELOG.md",
                "repos/aura-harness/changelog.d/h.md",
                "Harness entry",
            ),
            (
                "repos/aura-gateway/CHANGELOG.md",
                "repos/aura-gateway/changelog.d/g.md",
                "Gateway entry",
            ),
        ] {
            std::fs::create_dir_all(top.join(fragment).parent().unwrap()).unwrap();
            std::fs::write(top.join(changelog), "# Changelog\n\n## [Unreleased]\n").unwrap();
            std::fs::write(top.join(fragment), format!("### {title}\n\n- x\n")).unwrap();
        }
        dir
    }

    fn args(top: &Path, project: Option<&str>, (check, write): (bool, bool)) -> ChangelogArgs {
        ChangelogArgs {
            write,
            check,
            project: project.map(str::to_string),
            repo: Some(top.to_path_buf()),
        }
    }

    #[test]
    fn a_gateway_release_writes_only_the_gateways_changelog() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let dir = two_projects();
        let top = dir.path();
        run(&args(top, Some("gateway"), (false, true))).unwrap();
        let gateway = std::fs::read_to_string(top.join("repos/aura-gateway/CHANGELOG.md")).unwrap();
        assert!(gateway.contains("### Gateway entry"), "{gateway}");
        assert!(
            !top.join("repos/aura-gateway/changelog.d/g.md").exists(),
            "its fragment is gone"
        );
        let harness = std::fs::read_to_string(top.join("repos/aura-harness/CHANGELOG.md")).unwrap();
        assert!(
            !harness.contains("entry"),
            "the harness's is untouched: {harness}"
        );
        assert!(top.join("repos/aura-harness/changelog.d/h.md").exists());
    }

    #[test]
    fn check_covers_both_projects_and_names_the_one_with_a_duplicate() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let dir = two_projects();
        let top = dir.path();
        run(&args(top, None, (true, false))).unwrap();
        std::fs::write(
            top.join("repos/aura-gateway/CHANGELOG.md"),
            "# Changelog\n\n## [Unreleased]\n\n### Gateway entry\n",
        )
        .unwrap();
        let err = run(&args(top, None, (true, false))).unwrap_err();
        assert!(
            format!("{err:#}").contains("the gateway changelog"),
            "{err:#}"
        );
        assert!(
            run(&args(top, Some("harness"), (true, false))).is_ok(),
            "the harness is fine"
        );
    }

    #[test]
    fn the_newest_add_of_each_fragment_wins() {
        let log = "\u{0}300\n\nchangelog.d/b.md\n\u{0}200\n\nchangelog.d/a.md\nchangelog.d/b.md\n";
        let added = parse_added(log);
        assert_eq!(added.get("b.md"), Some(&300));
        assert_eq!(added.get("a.md"), Some(&200));
        assert_eq!(added.len(), 2);
    }
}
