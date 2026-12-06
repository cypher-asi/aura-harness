//! What the classifier reads of a landing, from git: its commits, the
//! changelog fragments it added and a summary of its diff.

use crate::git::{self, GitError};
use std::path::Path;
use std::time::Duration;

/// Git's empty tree: the parent a root commit is diffed against.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
/// Most commits of a landing read.
const MAX_COMMITS: usize = 50;
/// Most changelog fragments of a landing read.
const MAX_FRAGMENTS: usize = 4;

/// A landing as git has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LandingInput {
    /// The subjects of the commits it brought, oldest first
    pub subjects: Vec<String>,
    /// Their message bodies, joined
    pub bodies: String,
    /// Each changelog fragment it added: its path and its text
    pub fragments: Vec<(String, String)>,
    /// Every file it changed
    pub files: Vec<String>,
    /// `git diff --stat` of it
    pub diff_stat: String,
}

impl LandingInput {
    /// The PR title the queue would have given it: its first subject.
    #[must_use]
    pub fn title(&self) -> &str {
        self.subjects.first().map_or("", String::as_str)
    }

    /// The PR body the queue would have given it: every subject.
    #[must_use]
    pub fn body(&self) -> String {
        self.subjects
            .iter()
            .map(|subject| format!("- {subject}"))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Whether `path` is a changelog fragment: a `.md` file in a
/// `changelog.d` folder other than its README.
#[must_use]
pub fn is_fragment(path: &str) -> bool {
    let mut parts = path.rsplitn(2, '/');
    let name = parts.next().unwrap_or_default();
    let folder = parts.next().unwrap_or_default();
    let in_folder = folder == "changelog.d" || folder.ends_with("/changelog.d");
    in_folder
        && std::path::Path::new(name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
        && !name.eq_ignore_ascii_case("README.md")
}

/// What git says of `commit` in the repo at `top`, each command given
/// `limit`. A merge is read as the commits between its parents; any other
/// commit as itself.
///
/// # Errors
/// A git command failed or ran past `limit`.
pub async fn read(top: &Path, commit: &str, limit: Duration) -> Result<LandingInput, GitError> {
    let parents = git::run(top, &["rev-list", "--parents", "-n", "1", commit], limit).await?;
    let parents: Vec<&str> = parents.split_whitespace().skip(1).collect();
    let base = parents.first().copied().unwrap_or(EMPTY_TREE);
    let range = match parents.get(1) {
        Some(merged) => format!("{base}..{merged}"),
        None => format!("{commit}^!"),
    };
    let max = format!("--max-count={MAX_COMMITS}");
    let log = |format: &'static str| {
        let range = range.clone();
        let max = max.clone();
        async move {
            let args = ["log", "--no-merges", "--reverse", &max, format, &range];
            git::run(top, &args, limit).await
        }
    };
    let subjects = log("--format=%s").await?;
    let bodies = log("--format=%b").await?;
    let files = git::run(top, &["diff", "--name-only", base, commit], limit).await?;
    let added_args = ["diff", "--name-only", "--diff-filter=A", base, commit];
    let added = git::run(top, &added_args, limit).await?;
    let diff_stat = git::run(top, &["diff", "--stat=120", base, commit], limit).await?;
    let mut fragments = Vec::new();
    for path in added.lines().filter(|path| is_fragment(path)) {
        if fragments.len() == MAX_FRAGMENTS {
            break;
        }
        let spec = format!("{commit}:{path}");
        let text = git::run(top, &["show", &spec], limit).await?;
        fragments.push((path.to_string(), text));
    }
    Ok(LandingInput {
        subjects: lines(&subjects),
        bodies: bodies.trim().to_string(),
        fragments,
        files: lines(&files),
        diff_stat: diff_stat.trim().to_string(),
    })
}

/// Whether the repo at `top` has `commit`.
pub(crate) async fn has_commit(top: &Path, commit: &str, limit: Duration) -> bool {
    let object = format!("{commit}^{{commit}}");
    git::run(top, &["cat-file", "-e", &object], limit)
        .await
        .is_ok()
}

fn lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::is_fragment;

    #[test]
    fn fragments_are_markdown_files_of_a_changelog_folder_but_its_readme() {
        assert!(is_fragment("repos/aura-harness/changelog.d/fix-rus1.md"));
        assert!(is_fragment("changelog.d/fix-rus1.md"));
        assert!(!is_fragment("repos/aura-harness/changelog.d/README.md"));
        assert!(!is_fragment("docs/changelog.d.md"));
        assert!(!is_fragment("repos/aura-harness/changelog.d/notes.txt"));
        assert!(!is_fragment("CHANGELOG.md"));
    }
}
