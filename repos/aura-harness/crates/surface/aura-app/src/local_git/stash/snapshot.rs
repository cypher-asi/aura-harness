//! Construct Git's two-parent stash shape without ever copying the whole real index.
//! Only the final path-limited restore writes the checkout, after refs/stash is durable.
use super::{check_checkout, git, index_entry, read, valid_label, valid_path, valid_paths, Repo};
use git::is_object_id;
use std::path::Path;

pub(in crate::local_git) fn check_private_command(args: &[&str]) -> Result<(), String> {
    let allowed = match args {
        ["read-tree", head] => is_object_id(head),
        ["update-index", "--add", "--cacheinfo", mode, id, path] => {
            matches!(*mode, "100644" | "100755") && is_object_id(id) && valid_path(path)
        }
        ["add", "-u", "--", paths @ ..] => valid_paths(paths),
        ["diff", "--cached", "--name-only", "--no-renames", "--ignore-submodules=none", "-z", head] => {
            is_object_id(head)
        }
        ["write-tree"] => true,
        ["commit-tree", tree, "-p", head, "-m", label] => {
            is_object_id(tree) && is_object_id(head) && valid_label(label)
        }
        ["commit-tree", tree, "-p", head, "-p", index, "-m", label] => {
            [tree, head, index].into_iter().all(|id| is_object_id(id)) && valid_label(label)
        }
        _ => false,
    };
    if allowed {
        Ok(())
    } else {
        Err("invalid private stash operation".into())
    }
}

/// Start from HEAD and overlay the chosen stage-zero blobs, then only their worktree versions.
async fn trees(
    repo: &Repo,
    index: &Path,
    head: &str,
    paths: &[String],
) -> Result<(String, String), String> {
    git::snapshot(&repo.top, index, &["read-tree", head]).await?;
    for path in paths {
        let (mode, id) = index_entry(repo, path).await?;
        git::snapshot(
            &repo.top,
            index,
            &["update-index", "--add", "--cacheinfo", &mode, &id, path],
        )
        .await?;
    }
    let staged = git::snapshot(&repo.top, index, &["write-tree"]).await?;
    let diff = git::snapshot(
        &repo.top,
        index,
        &[
            "diff",
            "--cached",
            "--name-only",
            "--no-renames",
            "--ignore-submodules=none",
            "-z",
            head,
        ],
    )
    .await?;
    if diff
        .split_terminator('\0')
        .any(|p| !paths.iter().any(|s| s == p))
    {
        return Err("selected entries overlap other paths in HEAD".into());
    }
    let mut add = vec!["add", "-u", "--"];
    add.extend(paths.iter().map(String::as_str));
    git::snapshot(&repo.top, index, &add).await?;
    Ok((
        staged,
        git::snapshot(&repo.top, index, &["write-tree"]).await?,
    ))
}

async fn stash_commit(
    repo: &Repo,
    index: &Path,
    head: &str,
    staged: &str,
    working: &str,
    label: &str,
) -> Result<String, String> {
    let parent = git::snapshot(
        &repo.top,
        index,
        &["commit-tree", staged, "-p", head, "-m", label],
    )
    .await?;
    git::snapshot(
        &repo.top,
        index,
        &[
            "commit-tree",
            working,
            "-p",
            head,
            "-p",
            &parent,
            "-m",
            label,
        ],
    )
    .await
}

fn recovery(id: &str, paths: &[String]) -> String {
    let paths = paths
        .iter()
        .map(|p| format!("'{}'", p.replace('\'', "'\\''")))
        .collect::<Vec<_>>()
        .join(" ");
    format!("Stash {id}. From the original checkout root (POSIX shell), inspect git status first: these commands overwrite the named paths. Save any newer edits there, then run `git restore --source={id}^2 --staged -- {paths}` followed by `git restore --source={id} --worktree -- {paths}`. Check git status afterward; the stash is kept.")
}

pub(super) async fn save(repo: &Repo, paths: &[String], label: &str) -> Result<String, String> {
    let dir = tokio::task::spawn_blocking(tempfile::tempdir)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("creating private index directory: {e}"))?;
    let private = tokio::fs::canonicalize(dir.path())
        .await
        .map_err(|e| format!("locating private index: {e}"))?;
    let index = private.join("index");
    let head = read(repo, &["rev-parse", "--verify", "HEAD"]).await?;
    let (staged, working) = trees(repo, &index, &head, paths).await?;
    let id = stash_commit(repo, &index, &head, &staged, &working, label).await?;
    read(repo, &["stash", "store", "-m", label, &id])
        .await
        .map_err(|e| {
            format!("{e}; checkout not cleaned; inspect git stash list for {label} ({id})")
        })?;
    let guide = recovery(&id, paths);
    // Recheck the checkout after persistence. Never roll back or drop the saved copy.
    let clean = async {
        check_checkout(repo, paths).await?;
        if read(repo, &["rev-parse", "--verify", "HEAD"]).await? != head
            || trees(repo, &private.join("verify"), &head, paths).await? != (staged, working)
        {
            return Err("checkout changed while saving; not cleaning it".to_owned());
        }
        let mut restore = vec!["restore", "--source", &head, "--staged", "--worktree", "--"];
        restore.extend(paths.iter().map(String::as_str));
        read(repo, &restore).await
    }
    .await;
    match clean {
        Ok(_) => Ok(guide),
        Err(why) => Err(format!(
            "{why}; inspect the checkout before restoring. {guide}"
        )),
    }
}
